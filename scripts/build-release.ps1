# Build a release binary and package it into dist\DontreeCrab-<version>.zip
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1 -SkipBuild
#
# The fonts are embedded into the executable (include_bytes!), so only the
# SoundFont has to travel next to the exe.

param([switch]$SkipBuild)

$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

if (-not $SkipBuild) {
    if (-not (rustup target list --installed | Select-String -SimpleMatch "i686-pc-windows-msvc")) {
        throw "the 32-bit VST2 host needs the i686 target: rustup target add i686-pc-windows-msvc"
    }
    Write-Host "building release..."
    cargo build --release -p dontreecrab -p mkc -p mkg-pack -p chord-editor -p dontreecrab-tools
    Write-Host "building the 32-bit VST2 host..."
    cargo build --release --target i686-pc-windows-msvc -p vst-host32
}

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(.+)"').Matches[0].Groups[1].Value
$name = "DontreeCrab-$version"
$dist = Join-Path "dist" $name

Remove-Item -Recurse -Force $dist -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $dist | Out-Null

Copy-Item "target\release\DontreeCrab.exe" $dist
Copy-Item "target\release\DontreeCrabTools.exe" $dist
Copy-Item "target\release\mkc.exe" $dist
Copy-Item "target\release\mkg-pack.exe" $dist
Copy-Item "target\release\chord-editor.exe" $dist
Copy-Item "target\i686-pc-windows-msvc\release\vst-host32.exe" $dist
Copy-Item "README.md" $dist
Copy-Item "CHANGELOG.md" $dist
Copy-Item "docs\MKC-v0.1.md" $dist
Copy-Item "docs\MKG-v1.md" $dist
Copy-Item "docs\GTMID-v1.md" $dist
Copy-Item "docs\mkg-manifest.schema.json" $dist
Copy-Item "LICENSE" $dist
Copy-Item "THIRD_PARTY_NOTICES.md" $dist
Copy-Item -Recurse -Force "licenses" (Join-Path $dist "licenses")
Write-Host "bundled the player, tools, license and third-party notices"

$localesDir = Join-Path $dist "locales"
New-Item -ItemType Directory -Force $localesDir | Out-Null
Copy-Item "locales\*.po" $localesDir
Copy-Item "locales\*.pot" $localesDir
Copy-Item "locales\README.txt" $localesDir
Write-Host "bundled translation catalogs"

$fontLicenseDir = Join-Path $dist "assets\fonts"
New-Item -ItemType Directory -Force $fontLicenseDir | Out-Null
Copy-Item "assets\fonts\*.txt" $fontLicenseDir
Copy-Item -Recurse -Force "assets\fonts\egui" $fontLicenseDir
$packDir = Join-Path $fontLicenseDir "packs"
New-Item -ItemType Directory -Force $packDir | Out-Null
Copy-Item "assets\fonts\packs\*" $packDir
Write-Host "bundled font licenses and language font packs"

$sfxDir = Join-Path $dist "soundeffect"
New-Item -ItemType Directory -Force $sfxDir | Out-Null
Set-Content -Path (Join-Path $sfxDir "README.txt") -Value @"
Put up to 8 one-shot sound-effect files in this folder.
Supported formats: WAV, MP3, OGG.
The files are assigned to the MIDI Controller buttons 1-8 in file-name
order, so prefixes such as 01-, 02- make the order obvious.
Example: 01-applause.mp3, 02-drumroll.ogg, ...
"@
Write-Host "bundled the sound-effect folder"

# microGM (WTFPL 2.0) ships so the player makes sound on a fresh install;
# users can drop their own fonts next to it.
$sfDir = Join-Path $dist "soundfonts"
New-Item -ItemType Directory -Force $sfDir | Out-Null
Copy-Item "soundfonts\microgm.sf2" $sfDir
Copy-Item "licenses\WTFPL-2.0-microgm.txt" (Join-Path $sfDir "microGM-LICENSE.txt")
Write-Host "bundled microGM (WTFPL 2.0)"

$zip = Join-Path "dist" "$name.zip"
Remove-Item -Force $zip -ErrorAction SilentlyContinue
Compress-Archive -Path (Join-Path $dist "*") -DestinationPath $zip

$shaFile = "$zip.sha256"
$sha = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
Set-Content -Path $shaFile -Value "$sha  $([System.IO.Path]::GetFileName($zip))" -Encoding ascii
Write-Host "wrote $shaFile"

Write-Host ""
Write-Host "wrote $zip"
Write-Host "to register .kar files: .\$name\DontreeCrab.exe associate"
