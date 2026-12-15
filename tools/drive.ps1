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
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [StructLayout(LayoutKind.Sequential)] struct GUI { public int size, flags; public IntPtr active, focus, capture, menu, move, caret; public RECT r; }
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint t, ref GUI g);
  // Class name of whatever has the keyboard, in any process.
  public static string Focused() { var g = new GUI(); g.size = Marshal.SizeOf(g); GetGUIThreadInfo(0, ref g); var s = new StringBuilder(100); GetClassName(g.focus, s, 100); return s.ToString(); }
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] s);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  // Presses a key with others held down, for one window only: the real keyboard isn't touched.
  public static void Shortcut(IntPtr h, int key, bool ctrl, bool shift, bool alt) {
    uint p; uint t = GetWindowThreadProcessId(h, out p), me = GetCurrentThreadId(); AttachThreadInput(me, t, true);
    try { var s = new byte[256]; if (ctrl) s[0x11] = 0x80; if (shift) s[0x10] = 0x80; if (alt) s[0x12] = 0x80; SetKeyboardState(s);
      PostMessage(h, 0x100, (IntPtr)key, IntPtr.Zero); System.Threading.Thread.Sleep(150); SetKeyboardState(new byte[256]); }
    finally { AttachThreadInput(me, t, false); }
  }
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Each e, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  public static string ClassOf(IntPtr h) { var s = new StringBuilder(200); GetClassName(h, s, 200); return s.ToString(); }
  // Its title and the text of everything in it.
  public static string TextOf(IntPtr h) { var all = new StringBuilder(); var s = new StringBuilder(500); GetWindowText(h, s, 500); all.Append(s);
    EnumChildWindows(h, (c, l) => { GetWindowText(c, s, 500); all.Append(" | ").Append(s); return true; }, IntPtr.Zero); return all.ToString(); }
  public static IntPtr[] WindowsOf(uint[] ids) { var o = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (Array.IndexOf(ids, p) >= 0 && IsWindowVisible(h)) o.Add(h); return true; }, IntPtr.Zero); return o.ToArray(); }
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint a, bool i, uint p);
  [DllImport("kernel32.dll")] static extern IntPtr VirtualAllocEx(IntPtr p, IntPtr a, IntPtr n, uint t, uint f);
  [DllImport("kernel32.dll")] static extern bool WriteProcessMemory(IntPtr p, IntPtr a, byte[] b, IntPtr n, IntPtr w);
  [DllImport("kernel32.dll")] static extern bool VirtualFreeEx(IntPtr p, IntPtr a, IntPtr n, uint t);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  // Selects a row of a list. The list reads the details from its own process, so they are put there.
  public static void SelectRow(IntPtr list, int row) { uint id; GetWindowThreadProcessId(list, out id); var p = OpenProcess(0x38, false, id);
    var item = new byte[88]; BitConverter.GetBytes(3).CopyTo(item, 12); BitConverter.GetBytes(3).CopyTo(item, 16);
    var at = VirtualAllocEx(p, IntPtr.Zero, (IntPtr)88, 0x3000, 4); WriteProcessMemory(p, at, item, (IntPtr)88, IntPtr.Zero);
    SendMessage(list, 0x102B, (IntPtr)row, at); VirtualFreeEx(p, at, IntPtr.Zero, 0x8000); CloseHandle(p); }
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
}
'@
[void][Win]::SetProcessDpiAwarenessContext([IntPtr]::new(-4))

function Start-Browser([string]$Profile, [string]$Url) {
    # Set BROWSER_EXE to test a build other than the one in everyday use.
    $exe = if ($env:BROWSER_EXE) { $env:BROWSER_EXE } else { Join-Path $PSScriptRoot '..\target\release\browser.exe' }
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
    $at = [IntPtr]((([int](62 * $s)) -shl 16) -bor [int]((60 + 36 * $n) * $s))
    [void][Win]::PostMessage($p.MainWindowHandle, 0x201, [IntPtr]1, $at); [void][Win]::PostMessage($p.MainWindowHandle, 0x202, [IntPtr]0, $at)
}
function Get-Title($p) { $p.Refresh(); $p.MainWindowTitle }
function Save-Shot($p, [string]$Path) {
    $r = New-Object Win+RECT; [void][Win]::GetWindowRect($p.MainWindowHandle, [ref]$r)
    $b = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T); $g = [Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc()
    [void][Win]::PrintWindow($p.MainWindowHandle, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose(); $b.Save($Path); $b.Dispose()
}
# Clicks at a position in 96-dpi units inside the window. $Button: 'L', 'M'
function Click-At($p, [double]$x, [double]$y, [string]$Button = 'L') {
    $s = [Win]::GetDpiForWindow($p.MainWindowHandle) / 96; $at = [IntPtr](([int]($y * $s) -shl 16) -bor [int]($x * $s))
    $down, $up = if ($Button -eq 'M') { 0x207, 0x208 } else { 0x201, 0x202 }
    [void][Win]::PostMessage($p.MainWindowHandle, $down, [IntPtr]1, $at); [void][Win]::PostMessage($p.MainWindowHandle, $up, [IntPtr]0, $at)
}
function Drag-Tab($p, [double]$from, [double]$to) {
    $s = [Win]::GetDpiForWindow($p.MainWindowHandle) / 96; $y = [int](22 * $s) -shl 16; $h = $p.MainWindowHandle
    [void][Win]::PostMessage($h, 0x201, [IntPtr]1, [IntPtr]($y -bor [int]($from * $s)))
    1..10 | ForEach-Object { [void][Win]::PostMessage($h, 0x200, [IntPtr]1, [IntPtr]($y -bor [int](($from + ($to - $from) * $_ / 10) * $s))); Start-Sleep -Milliseconds 20 }
    [void][Win]::PostMessage($h, 0x202, [IntPtr]0, [IntPtr]($y -bor [int]($to * $s)))
}
# A shortcut for the browser window: Send-Shortcut $p 0x46 ctrl,shift
function Send-Shortcut($p, [int]$vk, [string[]]$held = @()) { [Win]::Shortcut((Get-Edit $p), $vk, $held -contains 'ctrl', $held -contains 'shift', $held -contains 'alt'); Start-Sleep -Milliseconds 350 }
function Select-Row([IntPtr]$list, [int]$row) { [Win]::SelectRow($list, $row) }
# Every visible window of the browser and its engine, apart from the main one: dialogs, lists, the engine's own bars.
function Get-Popups($p) { $ids = @($p.Id) + @(Get-EngineProcs $p | ForEach-Object ProcessId)
    @([Win]::WindowsOf([uint32[]]$ids) | Where-Object { $_ -ne $p.MainWindowHandle } | ForEach-Object { [pscustomobject]@{ Handle = $_; Class = [Win]::ClassOf($_); Text = [Win]::TextOf($_) } }) }
function Save-Window([IntPtr]$h, [string]$Path) {
    $r = New-Object Win+RECT; [void][Win]::GetWindowRect($h, [ref]$r); if ($r.R - $r.L -lt 10 -or $r.B - $r.T -lt 10) { return }
    $b = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T); $g = [Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc()
    [void][Win]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose(); $b.Save($Path); $b.Dispose()
}
# The main window as <prefix>.png and the others as <prefix>-1.png and so on.
function Save-Windows($p, [string]$prefix) { Save-Window $p.MainWindowHandle "$prefix.png"; $i = 0; foreach ($w in Get-Popups $p) { $i++; Save-Window $w.Handle "$prefix-$i.png" } }
# Sends real keys, but only while the browser is the window in front.
Add-Type -AssemblyName System.Windows.Forms
function Send-Keys($p, [string]$keys) {
    for ($i = 0; $i -lt 20 -and [Win]::GetForegroundWindow() -ne $p.MainWindowHandle; $i++) {
        [void][Win]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep -Milliseconds 100
    }
    if ([Win]::GetForegroundWindow() -ne $p.MainWindowHandle) { throw "Can't type: the browser is not the window in front (exited: $($p.HasExited))" }
    [Windows.Forms.SendKeys]::SendWait($keys); Start-Sleep -Milliseconds 250
}
# Windows reuses process ids, so a "child" older than its parent belongs to some earlier program.
function Get-Descendants([int[]]$roots) {
    $all = Get-CimInstance Win32_Process; $born = @{}; $all | ForEach-Object { $born[[int]$_.ProcessId] = $_.CreationDate }
    $ids = @($roots); $out = @()
    do {
        $new = @($all | Where-Object { $ids -contains $_.ParentProcessId -and $out.ProcessId -notcontains $_.ProcessId -and $_.CreationDate -ge $born[[int]$_.ParentProcessId] })
        $out += $new; $ids = @($new | ForEach-Object ProcessId)
    } while ($new)
    $out
}
# Engine processes started by this browser process only.
function Get-EngineProcs($p) { Get-Descendants $p.Id | Where-Object { $_.Name -eq 'msedgewebview2.exe' } }
function Close-Browser($p) { [void][Win]::PostMessage($p.MainWindowHandle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); if (-not $p.WaitForExit(5000)) { 'DID NOT EXIT' } }
