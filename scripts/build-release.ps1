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
    cargo build --release -p dontreecrab -p mkc -p mkg-pack -p chord-editor -p lyrics-editor -p mp4-metadata -p dontreecrab-tools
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
Copy-Item "target\release\lyrics-editor.exe" $dist
Copy-Item "target\release\mp4-metadata.exe" $dist
Copy-Item "target\i686-pc-windows-msvc\release\vst-host32.exe" $dist
if (-not (Test-Path "tools\ffmpeg\ffmpeg.exe")) {
    throw "tools\ffmpeg\ffmpeg.exe is missing; download the LGPL FFmpeg build before packaging"
}
Copy-Item "tools\ffmpeg\ffmpeg.exe" $dist
Copy-Item "README.md" $dist
if (Test-Path "CHANGELOG.md") {
    Copy-Item "CHANGELOG.md" $dist
}
Copy-Item "docs\MKC-v0.1.md" $dist
Copy-Item "docs\MKG-v1.md" $dist
Copy-Item "docs\GTMID-v1.md" $dist
Copy-Item "docs\MKP-v1.md" $dist
Copy-Item "docs\mkg-manifest.schema.json" $dist
Copy-Item "LICENSE" $dist
Copy-Item "THIRD_PARTY_NOTICES.md" $dist
Copy-Item -Recurse -Force "licenses" (Join-Path $dist "licenses")
Write-Host "bundled license and third-party notices"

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
Write-Host "bundled font licenses"

$fontPackDir = Join-Path $fontLicenseDir "packs"
New-Item -ItemType Directory -Force $fontPackDir | Out-Null
Copy-Item "assets\fonts\packs\*" $fontPackDir
Write-Host "bundled language font packs (Japanese, Korean, Chinese, Lao)"

$sfxDir = Join-Path $dist "soundeffect"
New-Item -ItemType Directory -Force $sfxDir | Out-Null
Set-Content -Path (Join-Path $sfxDir "README.txt") -Value @"
Put up to 8 one-shot sound-effect files in this folder.
Supported formats: WAV, MP3, OGG.
The files are assigned to the MIDI Controller buttons 1-8 in file-name
order, so prefixes such as 01-, 02- make the order obvious.
Example: 01-applause.mp3, 02-drumroll.ogg, ...
"@

$sfDir = Join-Path $dist "soundfonts"
New-Item -ItemType Directory -Force $sfDir | Out-Null
# microGM (WTFPL 2.0) is the only SoundFont we may redistribute, so it is the
# one that ships. The other fonts in the development tree must stay private.
$microgm = Get-ChildItem "soundfonts" -Filter "microgm.sf2" -ErrorAction SilentlyContinue |
    Select-Object -First 1
if ($microgm) {
    Copy-Item $microgm.FullName $sfDir
    Copy-Item "licenses\WTFPL-2.0-microgm.txt" (Join-Path $sfDir "microGM-LICENSE.txt")
    Write-Host "bundled microGM (WTFPL 2.0)"
} else {
    Set-Content -Path (Join-Path $sfDir "PUT-YOUR-SOUNDFONT-HERE.txt") -Value @"
Put a General MIDI SoundFont (*.sf2) in this folder.
The player picks the first .sf2 it finds here.
Suggested free fonts: GeneralUser GS, FluidR3_GM.
"@
}

$rhythmDir = Join-Path $dist "rhythms"
New-Item -ItemType Directory -Force $rhythmDir | Out-Null
Copy-Item "rhythms\*.mid" $rhythmDir -ErrorAction SilentlyContinue
Copy-Item "rhythms\*.midi" $rhythmDir -ErrorAction SilentlyContinue
if (Test-Path "rhythms\README.txt") {
    Copy-Item "rhythms\README.txt" $rhythmDir
}
$rhythmFiles = @(Get-ChildItem $rhythmDir -File | Where-Object { $_.Extension -in ".mid", ".midi" })
if ($rhythmFiles.Count -eq 0) {
    throw "no rhythm MIDI files found in rhythms\\"
}
Write-Host "bundled $($rhythmFiles.Count) rhythm files"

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
