# Starts the app, opens and closes the flyout the way a click does, and prints
# memory and processor time while it idles. Quit a running copy first.
#   cargo build --release
#   .\scripts\measure-idle.ps1 -Seconds 600
param([int]$Seconds = 30, [string]$App = "$PSScriptRoot\..\target\release\token-lens.exe")

$ErrorActionPreference = 'Stop'
Add-Type -Namespace TokenLens -Name Native -MemberDefinition @'
public delegate bool Each(IntPtr window, IntPtr data);
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string type, string title);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
[DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr data);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, System.Text.StringBuilder text, int size);
public static IntPtr Flyout(uint wanted) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((window, data) => {
        uint process; GetWindowThreadProcessId(window, out process);
        var text = new System.Text.StringBuilder(64); GetWindowTextW(window, text, 64);
        if (process != wanted || text.ToString() != "Token Lens" || !IsWindowVisible(window)) return true;
        found = window; return false;
    }, IntPtr.Zero);
    return found;
}
'@

function Get-Memory($process) {
    $counter = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($process.Id)"
    '{0:N1} MB' -f ($counter.WorkingSetPrivate / 1MB)
}

function Send-Click {
    $tray = [TokenLens.Native]::FindWindowW('TokenLens.Tray', [NullString]::Value)
    [void][TokenLens.Native]::PostMessageW($tray, 0x8001, [IntPtr]::Zero, [IntPtr]0x400)
}

function Get-Idle($process, $state) {
    Start-Sleep 3
    $process.Refresh(); $before = $process.TotalProcessorTime.TotalMilliseconds
    Start-Sleep $Seconds
    $process.Refresh(); $used = $process.TotalProcessorTime.TotalMilliseconds - $before
    "${state}: $(Get-Memory $process), $used ms of processor time in $Seconds s"
}

if (Get-Process token-lens -ErrorAction SilentlyContinue) { throw 'Token Lens already runs. Quit it first.' }
$process = Start-Process $App -PassThru
try {
    Get-Idle $process 'Never opened'

    $watch = [Diagnostics.Stopwatch]::StartNew()
    Send-Click
    while (($flyout = [TokenLens.Native]::Flyout($process.Id)) -eq [IntPtr]::Zero) {
        if ($watch.ElapsedMilliseconds -gt 5000) { throw 'The flyout did not open.' }
        Start-Sleep -Milliseconds 5
    }
    $opened = $watch.ElapsedMilliseconds
    Start-Sleep 1
    $flyout = [TokenLens.Native]::Flyout($process.Id)
    $rect = New-Object TokenLens.Native+Rect
    [void][TokenLens.Native]::GetWindowRect($flyout, [ref]$rect)
    "Open: $(Get-Memory $process), after $opened ms, $($rect.Right - $rect.Left) x $($rect.Bottom - $rect.Top) pixels at $($rect.Left), $($rect.Top)"

    Send-Click
    Start-Sleep 1
    if ([TokenLens.Native]::Flyout($process.Id) -ne [IntPtr]::Zero) { throw 'The flyout did not close.' }
    Get-Idle $process 'Closed again'
}
finally {
    if (-not $process.HasExited) { $process.Kill() }
}
