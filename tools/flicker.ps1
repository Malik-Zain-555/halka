# Toggles the layout while sampling one row of real screen pixels, and counts samples showing a
# colour that belongs to neither the page nor the browser. Use a page with a flat background.
param([string]$Url, [string]$Profile, [int]$Toggles = 20, [int]$PageColor = 0x204060, [switch]$Narrow)
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
Add-Type -ReferencedAssemblies System.Drawing @'
using System; using System.Collections.Generic; using System.Diagnostics; using System.Runtime.InteropServices; using System.Threading;
public static class Sampler {
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h); [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr d);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr d); [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr d);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr d, IntPtr o); [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr o);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint op);
  [StructLayout(LayoutKind.Sequential)] struct BI { public int size, w, h; public short planes, bits; public int comp, img, xp, yp, used, imp; }
  [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr d, ref BI b, uint u, out IntPtr bits, IntPtr s, uint o);
  static volatile bool stop; static Thread t; public static int Samples, Odd, Widest; public static Dictionary<int,int> Colours = new Dictionary<int,int>();
  public static List<int> Edges = new List<int>();
  public static void Start(int x, int y, int w, int[] known) {
    stop = false; Samples = Odd = Widest = 0; Colours.Clear(); Edges.Clear();
    t = new Thread(() => { var scr = GetDC(IntPtr.Zero); var dc = CreateCompatibleDC(scr); IntPtr bits; var b = new BI { size = 40, w = w, h = -1, planes = 1, bits = 32 };
      var bmp = CreateDIBSection(dc, ref b, 0, out bits, IntPtr.Zero, 0); var old = SelectObject(dc, bmp); var px = new int[w];
      while (!stop) { BitBlt(dc, 0, 0, w, 1, scr, x, y, 0x00CC0020); Marshal.Copy(bits, px, 0, w); Samples++; int odd = 0, page = 0;
        for (int i = 0; i < w; i++) { int c = px[i] & 0xFFFFFF; if (c == known[0]) page++; if (Array.IndexOf(known, c) < 0) { odd++; int n; Colours.TryGetValue(c, out n); Colours[c] = n + 1; } }
        Edges.Add(w - page); if (odd > 2) { Odd++; Widest = Math.Max(Widest, odd); } Thread.Sleep(1); }
      SelectObject(dc, old); DeleteObject(bmp); DeleteDC(dc); ReleaseDC(IntPtr.Zero, scr); }); t.Start(); }
  public static void Stop() { stop = true; t.Join(); }
}
'@
$p = Start-Browser $Profile $Url; Start-Sleep 5
try {
    $r = New-Object Win+RECT; [void][Win]::GetWindowRect($p.MainWindowHandle, [ref]$r)
    # A row with no text in it: near the bottom of the window, between the tabs and the footer button.
    $y = $r.T + 560; $x = $r.L + 8; $w = $r.R - $r.L - 16 - 18
    $known = $PageColor, 0x17191D, 0xDDE1E6 # the page, and the sidebar in dark and light themes
    [void][Win]::SetWindowPos($p.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x13) # keep on top
    if ($Narrow) { Click-At $p 24 62; Start-Sleep 1 }
    [Sampler]::Start($x, $y, $w, $known)
    1..$Toggles | ForEach-Object {
        $side = $script:on; $script:on = -not $side
        if ($Narrow) { Click-At $p 26 768 } elseif ($side) { Click-At $p 24 22 } else { Click-At $p 24 62 }
        Start-Sleep -Milliseconds 450
    }
    [Sampler]::Stop()
    $steps = @([Sampler]::Edges | Select-Object -Unique).Count
    "toggles $Toggles  samples $([Sampler]::Samples)  odd samples $([Sampler]::Odd)  widest $([Sampler]::Widest) px  distinct sidebar positions seen $steps"
    [Sampler]::Colours.GetEnumerator() | Sort-Object Value -Descending | Select-Object -First 4 | ForEach-Object { '  colour #{0:X6}: {1} px in total' -f $_.Key, $_.Value }
} finally { if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force } }
