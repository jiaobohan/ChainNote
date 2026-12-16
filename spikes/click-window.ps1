# Captures a running spike window and optionally simulates a click or drag.
# -HoldControl keeps Ctrl pressed during the click (used by the M5.5 link probe).
# This is M2/M5/M5.5 interaction-probe tooling only; the application build never references it.

param(
    [Parameter(Mandatory = $true)][string]$Executable,
    [Parameter(Mandatory = $true)][string]$Output,
    [string[]]$Arguments = @(),
    [int]$WaitSeconds = 6,
    [double]$SettleSeconds = 1.5,
    [string]$KeysToSend = "",
    [int]$Width = 0,
    [int]$Height = 0,
    [int]$ClickX = -1,
    [int]$ClickY = -1,
    [int]$DragX = -1,
    [int]$DragY = -1,
    [string]$KeysAfterClick = "",
    [switch]$HoldControl
)

$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class WindowCaptureNative {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);

    [DllImport("user32.dll")]
    public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint flags);

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);

    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);

    [DllImport("user32.dll")]
    public static extern bool SetCursorPos(int x, int y);

    [DllImport("user32.dll")]
    public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);

    [DllImport("user32.dll")]
    public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
}
"@

$startParameters = @{ FilePath = $Executable; PassThru = $true }
if ($Arguments.Count -gt 0) {
    $startParameters.ArgumentList = $Arguments
}
$process = Start-Process @startParameters
try {
    $deadline = (Get-Date).AddSeconds($WaitSeconds)
    $handle = [IntPtr]::Zero
    $processId = [uint32]$process.Id
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 250
        $process.Refresh()
        if ($process.HasExited) {
            throw "Process exited before a window was captured (exit=$($process.ExitCode))."
        }

        $script:bestHandle = [IntPtr]::Zero
        $script:bestArea = 0
        $callback = [WindowCaptureNative+EnumWindowsProc]{
            param($hWnd, $lParam)
            $windowProcessId = [uint32]0
            [void][WindowCaptureNative]::GetWindowThreadProcessId($hWnd, [ref]$windowProcessId)
            if ($windowProcessId -eq $processId -and [WindowCaptureNative]::IsWindowVisible($hWnd)) {
                $windowRect = New-Object WindowCaptureNative+RECT
                if ([WindowCaptureNative]::GetWindowRect($hWnd, [ref]$windowRect)) {
                    $area = ($windowRect.Right - $windowRect.Left) * ($windowRect.Bottom - $windowRect.Top)
                    if ($area -gt $script:bestArea) {
                        $script:bestArea = $area
                        $script:bestHandle = $hWnd
                    }
                }
            }
            return $true
        }
        [void][WindowCaptureNative]::EnumWindows($callback, [IntPtr]::Zero)
        if ($script:bestArea -gt 40000) {
            $handle = $script:bestHandle
            break
        }
    }
    if ($handle -eq [IntPtr]::Zero) {
        throw "No sufficiently large window found within $WaitSeconds seconds."
    }

    [void][WindowCaptureNative]::SetForegroundWindow($handle)
    Start-Sleep -Milliseconds ([int]($SettleSeconds * 1000))
    if ($Width -gt 0 -and $Height -gt 0) {
        [void][WindowCaptureNative]::SetWindowPos(
            $handle, [IntPtr]::Zero, 0, 0, $Width, $Height, 0x0002 -bor 0x0004
        )
        Start-Sleep -Milliseconds 800
    }
    if ($KeysToSend -ne "") {
        Add-Type -AssemblyName System.Windows.Forms
        [System.Windows.Forms.SendKeys]::SendWait($KeysToSend)
        Start-Sleep -Milliseconds 800
    }

    $rect = New-Object WindowCaptureNative+RECT
    if (-not [WindowCaptureNative]::GetWindowRect($handle, [ref]$rect)) {
        throw "GetWindowRect failed."
    }
    if ($ClickX -ge 0 -and $ClickY -ge 0) {
        [void][WindowCaptureNative]::SetForegroundWindow($handle)
        [void][WindowCaptureNative]::SetCursorPos($rect.Left + $ClickX, $rect.Top + $ClickY)
        if ($HoldControl) {
            [WindowCaptureNative]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
        }
        Start-Sleep -Milliseconds 250
        [WindowCaptureNative]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
        if ($DragX -ge 0 -and $DragY -ge 0) {
            $steps = 12
            for ($i = 1; $i -le $steps; $i++) {
                $x = [int]($rect.Left + $ClickX + ($DragX - $ClickX) * $i / $steps)
                $y = [int]($rect.Top + $ClickY + ($DragY - $ClickY) * $i / $steps)
                [void][WindowCaptureNative]::SetCursorPos($x, $y)
                Start-Sleep -Milliseconds 25
            }
            [void][WindowCaptureNative]::SetCursorPos($rect.Left + $DragX, $rect.Top + $DragY)
        }
        [WindowCaptureNative]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
        if ($HoldControl) {
            [WindowCaptureNative]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
        }
        Start-Sleep -Milliseconds 1000
        if (-not [WindowCaptureNative]::GetWindowRect($handle, [ref]$rect)) {
            throw "GetWindowRect failed after click."
        }
        if ($KeysAfterClick -ne "") {
            Add-Type -AssemblyName System.Windows.Forms
            [System.Windows.Forms.SendKeys]::SendWait($KeysAfterClick)
            Start-Sleep -Milliseconds 800
        }
    }
    $width = $rect.Right - $rect.Left
    $height = $rect.Bottom - $rect.Top
    if ($width -le 0 -or $height -le 0) {
        throw "Invalid window size ${width}x${height}."
    }

    $captureStarted = Get-Date
    $bitmap = New-Object System.Drawing.Bitmap $width, $height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $hdc = $graphics.GetHdc()
        try {
            $ok = [WindowCaptureNative]::PrintWindow($handle, $hdc, 2) # PW_RENDERFULLCONTENT
        }
        finally {
            $graphics.ReleaseHdc($hdc)
        }
        if (-not $ok) {
            throw "PrintWindow failed."
        }
        $bitmap.Save($Output, [System.Drawing.Imaging.ImageFormat]::Png)
    }
    finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }

    $captureMilliseconds = ((Get-Date) - $captureStarted).TotalMilliseconds
    Write-Host "captured $Output (${width}x${height}) capture_ms=$([math]::Round($captureMilliseconds, 1))"
}
finally {
    if (-not $process.HasExited) {
        [void]$process.CloseMainWindow()
        Start-Sleep -Seconds 2
        if (-not $process.HasExited) {
            Stop-Process -Id $process.Id -Force
        }
    }
}
