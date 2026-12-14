# Helpers for driving the real browser window in manual and scripted checks.
# Dot-source it:  . .\tools\drive.ps1
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Win {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, StringBuilder l);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
}
'@
[void][Win]::SetProcessDpiAwarenessContext([IntPtr]::new(-4))

function Start-Browser([string]$Profile, [string]$Url) {
    $exe = Join-Path $PSScriptRoot '..\target\release\browser.exe'
    $a = @('--profile', "`"$Profile`""); if ($Url) { $a += $Url }
    $p = Start-Process $exe -ArgumentList $a -PassThru
    for ($i = 0; $i -lt 100 -and $p.MainWindowHandle -eq 0; $i++) { Start-Sleep -Milliseconds 50; $p.Refresh() }
    $p
}
function Get-Edit($p) { [Win]::FindWindowEx($p.MainWindowHandle, [IntPtr]::Zero, 'EDIT', $null) }
function Get-Address($p) { $b = New-Object Text.StringBuilder 4096; [void][Win]::SendMessage((Get-Edit $p), 0x0D, [IntPtr]4096, $b); $b.ToString() }
function Set-Address($p, [string]$t) { [void][Win]::SendMessage((Get-Edit $p), 0x0C, [IntPtr]::Zero, $t) }
function Send-Key($p, [int]$vk) { [void][Win]::PostMessage((Get-Edit $p), 0x100, [IntPtr]$vk, [IntPtr]0) }
function Open-Address($p, [string]$t) { Set-Address $p $t; Send-Key $p 0x0D }
# Button 0 = back, 1 = forward, 2 = reload/stop
function Click-Nav($p, [int]$n) {
    $s = [Win]::GetDpiForWindow($p.MainWindowHandle) / 96
    $at = [IntPtr]((([int](62 * $s)) -shl 16) -bor [int]((24 + 36 * $n) * $s))
    [void][Win]::PostMessage($p.MainWindowHandle, 0x201, [IntPtr]1, $at); [void][Win]::PostMessage($p.MainWindowHandle, 0x202, [IntPtr]0, $at)
}
function Get-Title($p) { $p.Refresh(); $p.MainWindowTitle }
function Save-Shot($p, [string]$Path) {
    $r = New-Object Win+RECT; [void][Win]::GetWindowRect($p.MainWindowHandle, [ref]$r)
    $b = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T); $g = [Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc()
    [void][Win]::PrintWindow($p.MainWindowHandle, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose(); $b.Save($Path); $b.Dispose()
}
# Engine processes started by this browser process only.
function Get-EngineProcs($p) {
    $all = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
    $ids = @($p.Id); $out = @()
    do { $new = @($all | Where-Object { $ids -contains $_.ParentProcessId -and $out.ProcessId -notcontains $_.ProcessId }); $out += $new; $ids = $new.ProcessId } while ($new)
    $out
}
function Close-Browser($p) { [void][Win]::PostMessage($p.MainWindowHandle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); if (-not $p.WaitForExit(5000)) { 'DID NOT EXIT' } }
