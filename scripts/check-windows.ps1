# Read-only device/codec inspection. Does not capture the desktop or start Floe.
# Run from PowerShell: .\check-windows.ps1
$ErrorActionPreference = 'Stop'
try {
    $ffmpeg = (Get-Command ffmpeg.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    $ffprobe = (Get-Command ffprobe.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    $devices = & $ffmpeg -hide_banner -devices
    if ($LASTEXITCODE -ne 0 -or -not ($devices -match '\bgdigrab\b')) {
        throw 'This FFmpeg build does not list the Windows gdigrab capture device.'
    }
    $encoders = & $ffmpeg -hide_banner -encoders
    if ($LASTEXITCODE -ne 0 -or -not ($encoders -match '\blibx264\b')) {
        throw 'This FFmpeg build does not list the libx264 H.264 encoder.'
    }
    $probeVersion = & $ffprobe -version
    if ($LASTEXITCODE -ne 0) { throw 'ffprobe could not run.' }
    Write-Output "Recorder: $ffmpeg"
    Write-Output "Inspector: $($probeVersion[0])"
    Write-Output 'Ready to try a recording. No screen input was opened by this check.'
    exit 0
} catch {
    [Console]::Error.WriteLine("Preflight failed: $($_.Exception.Message)")
    [Console]::Error.WriteLine('Install FFmpeg with ffmpeg.exe and ffprobe.exe on PATH, then reopen PowerShell or Floe.')
    exit 1
}
