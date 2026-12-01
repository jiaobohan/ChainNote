# Regenerates the packaged icon assets from ui/icon.svg:
#
#   packaging/icons/<size>.png       native render per size listed in
#                                    packaging/icons/sizes.txt (16-256); consumed
#                                    by the Linux hicolor theme and build.rs
#   ui/icon.png                      byte copy of packaging/icons/256.png, the
#                                    window/taskbar icon used by Slint
#   packaging/windows/chainnote.ico  multi-size (16-256) Windows icon
#
#   powershell -ExecutionPolicy Bypass -File scripts/gen-icon.ps1
#
# The SVG is a full illustration (gradients, drop shadows, grain), so a real
# SVG renderer is required. The script drives a locally installed Chrome or
# Edge in headless mode and renders each icon size natively (rather than
# downscaling one large bitmap), then packs the Windows icon with .NET.
# Assets are committed, so builds never run this script; rerun it when
# ui/icon.svg changes. On Linux/macOS run scripts/gen-icon.sh for the PNGs and
# regenerate the .ico on Windows with this script afterwards.

[CmdletBinding()]
param(
    [string]$SvgPath = "ui/icon.svg",
    [string]$IcoPath = "packaging/windows/chainnote.ico",
    [string]$IconDir = "packaging/icons",
    [string]$PngPath = "ui/icon.png"
)

$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

Add-Type -AssemblyName System.Drawing

# Sizes come from the committed manifest shared with build.rs,
# scripts/gen-icon.sh, the packaging scripts and tests/m9_icons.rs.
$sizesFile = Join-Path $IconDir "sizes.txt"
if (-not (Test-Path $sizesFile)) {
    throw "missing icon size manifest: $sizesFile"
}
$iconSizes = @(
    Get-Content -LiteralPath $sizesFile |
        ForEach-Object { $_.Trim() } |
        Where-Object { $_ } |
        ForEach-Object { [int]$_ }
)
if ($iconSizes.Count -eq 0) {
    throw "$sizesFile lists no icon sizes"
}

function Find-Browser {
    if ($env:CHROME_PATH -and (Test-Path $env:CHROME_PATH)) {
        return $env:CHROME_PATH
    }
    $candidates = @(
        "$env:ProgramFiles\Google\Chrome\Application\chrome.exe",
        "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe",
        "$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe",
        "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe",
        "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
    )
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path $candidate)) {
            return $candidate
        }
    }
    throw "Chrome or Edge not found; set CHROME_PATH to a Chromium-based browser"
}

# Writes a host page with explicit pixel dimensions. Viewport units (vw/vh)
# are unreliable in headless screenshots at small window sizes, so the page and
# the <img> are sized in device pixels instead.
function New-HostPage([string]$Directory, [int]$Size) {
    $page = Join-Path $Directory "host-$Size.html"
    $html = @"
<!doctype html>
<html><head><meta charset="utf-8"><style>
html,body{margin:0;padding:0;background:transparent;overflow:hidden;width:${Size}px;height:${Size}px}
img{display:block;width:${Size}px;height:${Size}px}
</style></head><body><img src="icon.svg"></body></html>
"@
    Set-Content -Path $page -Value $html -Encoding utf8
    return $page
}

# Render the SVG at exactly $Size x $Size with a transparent background.
function Render-Icon([string]$Browser, [string]$HostPage, [int]$Size, [string]$OutputPath) {
    $arguments = @(
        "--headless=new",
        "--disable-gpu",
        "--hide-scrollbars",
        "--force-device-scale-factor=1",
        "--window-size=$Size,$Size",
        "--default-background-color=00000000",
        "--screenshot=$OutputPath",
        ([System.Uri]$HostPage).AbsoluteUri
    )
    $process = Start-Process -FilePath $Browser -ArgumentList $arguments -Wait -PassThru -NoNewWindow
    if ($process.ExitCode -ne 0 -or -not (Test-Path $OutputPath)) {
        throw "headless render at ${Size}px failed (exit code $($process.ExitCode))"
    }
    $bitmap = [System.Drawing.Bitmap]::FromFile($OutputPath)
    if ($bitmap.Width -ne $Size -or $bitmap.Height -ne $Size) {
        $bitmap.Dispose()
        throw "headless render produced $($bitmap.Width)x$($bitmap.Height) instead of ${Size}x${Size}"
    }
    return $bitmap
}

# 32bpp BMP entry: BITMAPINFOHEADER + bottom-up BGRA rows + empty AND mask.
function ConvertTo-IcoBitmapBytes([System.Drawing.Bitmap]$bitmap) {
    $width = $bitmap.Width
    $height = $bitmap.Height
    $pixels = New-Object System.Drawing.Rectangle(0, 0, $width, $height)
    $data = $bitmap.LockBits(
        $pixels,
        [System.Drawing.Imaging.ImageLockMode]::ReadOnly,
        [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $stride = $data.Stride
    $buffer = New-Object byte[] ($stride * $height)
    [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $buffer, 0, $buffer.Length)
    $bitmap.UnlockBits($data)

    $stream = New-Object System.IO.MemoryStream
    $writer = New-Object System.IO.BinaryWriter($stream)
    try {
        $writer.Write([uint32]40)
        $writer.Write([int32]$width)
        $writer.Write([int32]($height * 2))
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]0)
        $writer.Write([uint32]($width * $height * 4))
        foreach ($value in 0, 0, 0, 0) {
            $writer.Write([uint32]$value)
        }
        for ($y = $height - 1; $y -ge 0; $y--) {
            $writer.Write($buffer, $y * $stride, $stride)
        }
        $maskStride = [math]::Ceiling($width / 32.0) * 4
        $mask = New-Object byte[] ($maskStride * $height)
        $writer.Write($mask)
        $writer.Flush()
        return ,$stream.ToArray()
    } finally {
        $writer.Dispose()
        $stream.Dispose()
    }
}

$svg = (Resolve-Path $SvgPath).Path
$browser = Find-Browser
$workDir = Join-Path ([System.IO.Path]::GetTempPath()) ("chainnote-icon-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $workDir | Out-Null
$iconDirPath = Join-Path (Get-Location) $IconDir
New-Item -ItemType Directory -Force -Path $iconDirPath | Out-Null

try {
    Copy-Item $svg (Join-Path $workDir "icon.svg")

    Write-Host "Rendering $svg with $(Split-Path -Leaf $browser)"
    $entries = @()
    foreach ($size in $iconSizes) {
        $renderPath = Join-Path $workDir "icon-$size.png"
        $hostPage = New-HostPage -Directory $workDir -Size $size
        $bitmap = Render-Icon -Browser $browser -HostPage $hostPage -Size $size -OutputPath $renderPath
        try {
            # Native render for the Linux theme and the build.rs size checks.
            $iconPath = Join-Path $iconDirPath "$size.png"
            $bitmap.Save($iconPath, [System.Drawing.Imaging.ImageFormat]::Png)
            $payload = if ($size -ge 256) {
                # Reuse the saved file so the .ico, Linux theme and Slint icon
                # are byte-identical.
                [System.IO.File]::ReadAllBytes($iconPath)
            } else {
                ConvertTo-IcoBitmapBytes $bitmap
            }
            $entries += [pscustomobject]@{ Size = $size; Data = $payload }
        } finally {
            $bitmap.Dispose()
        }
    }

    $icoStream = New-Object System.IO.MemoryStream
    $icoWriter = New-Object System.IO.BinaryWriter($icoStream)
    try {
        $icoWriter.Write([uint16]0)
        $icoWriter.Write([uint16]1)
        $icoWriter.Write([uint16]$entries.Count)
        $offset = 6 + 16 * $entries.Count
        foreach ($entry in $entries) {
            $dimension = if ($entry.Size -ge 256) { 0 } else { $entry.Size }
            $icoWriter.Write([byte]$dimension)
            $icoWriter.Write([byte]$dimension)
            $icoWriter.Write([byte]0)
            $icoWriter.Write([byte]0)
            $icoWriter.Write([uint16]1)
            $icoWriter.Write([uint16]32)
            $icoWriter.Write([uint32]$entry.Data.Length)
            $icoWriter.Write([uint32]$offset)
            $offset += $entry.Data.Length
        }
        foreach ($entry in $entries) {
            $icoWriter.Write($entry.Data)
        }
        $icoWriter.Flush()
        $icoBytes = $icoStream.ToArray()
    } finally {
        $icoWriter.Dispose()
        $icoStream.Dispose()
    }

    $icoDirectory = Split-Path -Parent $IcoPath
    if ($icoDirectory) {
        New-Item -ItemType Directory -Force -Path $icoDirectory | Out-Null
    }
    [System.IO.File]::WriteAllBytes((Join-Path (Get-Location) $IcoPath), $icoBytes)

    $pngDirectory = Split-Path -Parent $PngPath
    if ($pngDirectory) {
        New-Item -ItemType Directory -Force -Path $pngDirectory | Out-Null
    }
    # Same bytes as the 256 entry so build.rs can compare them directly.
    Copy-Item (Join-Path $iconDirPath "256.png") (Join-Path (Get-Location) $PngPath) -Force

    Write-Host "Wrote $IcoPath ($($iconSizes.Count) sizes), $IconDir/*.png and $PngPath"
} finally {
    Remove-Item -Recurse -Force $workDir -ErrorAction SilentlyContinue
}
