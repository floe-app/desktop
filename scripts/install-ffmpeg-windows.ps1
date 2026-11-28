<#
.SYNOPSIS
  Installs ffmpeg.exe and ffprobe.exe (with libx264) for Floe on Windows.

.DESCRIPTION
  Floe shells out to `ffmpeg` and `ffprobe` (capture, probing and export, H.264 via libx264).
  Windows resolves a bare program name from the directory of the running executable before
  PATH, so placing both files next to floe.exe is enough; no PATH change is needed.

  Downloads a pinned release of the gyan.dev "essentials" build (GPL v3, includes libx264)
  from its GitHub mirror, verifies the SHA-256 of the archive, extracts only ffmpeg.exe and
  ffprobe.exe, then confirms the libx264 encoder is present.

  Floe does not redistribute these binaries: running this script downloads them from their
  publisher and they remain under the FFmpeg/x264 (GPL v3) licence terms.

.PARAMETER Destination
  Directory that receives ffmpeg.exe and ffprobe.exe. Defaults to the directory of this script
  when floe.exe is next to it (the release zip layout); otherwise it must be given.

.PARAMETER GitHubPath
  CI helper: also appends Destination to $GITHUB_PATH so later workflow steps see the tools.

.PARAMETER Url
.PARAMETER Sha256
  Override the pinned download (both must be given together). Used for testing/mirrors.

.PARAMETER SkipVerify
  Skip running the extracted binaries (only for testing on non-Windows hosts).
#>
[CmdletBinding()]
param(
  [string]$Destination,
  [switch]$GitHubPath,
  [string]$Url,
  [string]$Sha256,
  [switch]$SkipVerify
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest is very slow with the progress bar on 5.1

# Pinned: https://github.com/GyanD/codexffmpeg/releases/tag/9.1 (asset digest published by GitHub).
$PinnedUrl    = 'https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip'
$PinnedSha256 = 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd'

if ([bool]$Url -ne [bool]$Sha256) { throw 'Pass -Url and -Sha256 together, or neither.' }
if (-not $Url) { $Url = $PinnedUrl; $Sha256 = $PinnedSha256 }

if (-not $Destination) {
  if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'floe.exe')) { $Destination = $PSScriptRoot }
  else { throw 'Pass -Destination <folder> (floe.exe was not found next to this script).' }
}
[void][System.IO.Directory]::CreateDirectory($Destination)
$Destination = (Resolve-Path -LiteralPath $Destination).Path

try { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12 } catch { }

$work = Join-Path ([System.IO.Path]::GetTempPath()) ("floe-ffmpeg-" + [guid]::NewGuid().ToString('N'))
[void][System.IO.Directory]::CreateDirectory($work)
try {
  $archive = Join-Path $work 'ffmpeg.zip'
  Write-Host "Downloading $Url"
  Invoke-WebRequest -Uri $Url -OutFile $archive -UseBasicParsing

  $actual = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($actual -ne $Sha256.ToLowerInvariant()) {
    throw "SHA-256 mismatch for the ffmpeg archive. Expected $Sha256 but got $actual."
  }
  Write-Host "SHA-256 verified: $actual"

  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $zip = [System.IO.Compression.ZipFile]::OpenRead($archive)
  try {
    foreach ($name in 'ffmpeg.exe', 'ffprobe.exe') {
      $entry = $zip.Entries | Where-Object { $_.FullName -match "(^|/)bin/$([regex]::Escape($name))$" } | Select-Object -First 1
      if (-not $entry) { throw "$name was not found in the archive." }
      [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $Destination $name), $true)
    }
  } finally { $zip.Dispose() }
} finally {
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}

if (-not $SkipVerify) {
  # Consume all stdout before inspecting exit status. Piping ffprobe into Select-Object
  # -First can stop the native process early on Windows PowerShell 5.1. Leave stderr
  # as stderr (merging it with stdout can throw under ErrorActionPreference=Stop).
  $encoders = @(& (Join-Path $Destination 'ffmpeg.exe') -hide_banner -encoders)
  if ($LASTEXITCODE -ne 0) { throw "ffmpeg.exe -encoders failed (exit $LASTEXITCODE)." }
  if (-not ($encoders -match '^\s*V\S+\s+libx264\s')) { throw 'The installed ffmpeg has no libx264 encoder.' }
  $probeVersion = @(& (Join-Path $Destination 'ffprobe.exe') -version)
  if ($LASTEXITCODE -ne 0) { throw "ffprobe.exe -version failed (exit $LASTEXITCODE)." }
  Write-Host $probeVersion[0]
}

if ($GitHubPath) {
  if (-not $env:GITHUB_PATH) { throw '-GitHubPath was given but GITHUB_PATH is not set.' }
  Add-Content -LiteralPath $env:GITHUB_PATH -Value $Destination -Encoding utf8
}

$suffix = if ($SkipVerify) { " (not verified)" } else { " (libx264 verified)" }
Write-Host "Installed ffmpeg.exe and ffprobe.exe into $Destination$suffix"
