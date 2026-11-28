# Read-only device/codec inspection. Does not capture the desktop or start Floe.
# Run from PowerShell: .\check-windows.ps1
$ErrorActionPreference = 'Stop'
function Resolve-Tool([string] $Name) {
    # Packaged installs may put the encoder in the same directory as the app.
    $sibling = Join-Path $PSScriptRoot $Name
    if ((Test-Path -LiteralPath (Join-Path $PSScriptRoot 'floe.exe')) -and
        (Test-Path -LiteralPath $sibling -PathType Leaf)) { return $sibling }
    return (Get-Command $Name -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
}
try {
    $ffmpeg = Resolve-Tool 'ffmpeg.exe'
    $ffprobe = Resolve-Tool 'ffprobe.exe'
    $devices = & $ffmpeg -hide_banner -devices
    if ($LASTEXITCODE -ne 0 -or -not ($devices -match '\bgdigrab\b')) {
        throw 'This FFmpeg build does not list the Windows gdigrab capture device.'
    }
    $encoders = & $ffmpeg -hide_banner -encoders
    if ($LASTEXITCODE -ne 0 -or -not ($encoders -match '^\s*V\S+\s+libx264\s')) {
        throw 'This FFmpeg build does not list the libx264 H.264 encoder.'
    }
    $probeVersion = @(& $ffprobe -version)
    if ($LASTEXITCODE -ne 0) { throw 'ffprobe could not run.' }
    Write-Output "Recorder: $ffmpeg"
    Write-Output "Inspector: $($probeVersion[0])"
    Write-Output 'Ready to try a recording. No screen input was opened by this check.'
    exit 0
} catch {
    [Console]::Error.WriteLine("Preflight failed: $($_.Exception.Message)")
    [Console]::Error.WriteLine('Run install-ffmpeg-windows.ps1 from the extracted Floe folder, or install both tools on PATH.')
    exit 1
}
