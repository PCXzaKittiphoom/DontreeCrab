# Download an LGPL FFmpeg Windows build for the optional video background and
# copy ffmpeg.exe into tools\ffmpeg\ (ignored by git; build-release.ps1 bundles
# it into the release zip next to DontreeCrab.exe).
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\fetch-ffmpeg.ps1
param(
    [string]$Url = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-lgpl.zip"
)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$tempDir = Join-Path $env:TEMP "dontreecrab-ffmpeg"
$zip = Join-Path $tempDir "ffmpeg-lgpl.zip"
New-Item -ItemType Directory -Force $tempDir | Out-Null
Write-Host "downloading LGPL FFmpeg build..."
& curl.exe -L --fail --retry 2 -o $zip $Url
if ($LASTEXITCODE -ne 0) { throw "FFmpeg download failed" }
$extract = Join-Path $tempDir "extract"
Remove-Item -Recurse -Force $extract -ErrorAction SilentlyContinue
Expand-Archive -Path $zip -DestinationPath $extract -Force
$ffmpeg = Get-ChildItem $extract -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
$license = Get-ChildItem $extract -Recurse -Filter "LICENSE.txt" | Select-Object -First 1
if (-not $ffmpeg) { throw "ffmpeg.exe was not found in the downloaded archive" }
New-Item -ItemType Directory -Force "tools\ffmpeg" | Out-Null
Copy-Item $ffmpeg.FullName "tools\ffmpeg\ffmpeg.exe" -Force
if ($license) {
    New-Item -ItemType Directory -Force "licenses" | Out-Null
    Copy-Item $license.FullName "licenses\FFmpeg-LICENSE.txt" -Force
}
Write-Host "wrote tools\ffmpeg\ffmpeg.exe"
