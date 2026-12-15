# Checks the System / Light / Dark switch: the window, its menus and pages, with Windows said to be light.
# -Sites also opens real sites and says how dark each is (0 black, 255 white). Pictures go to -Shots.
param([string]$Shots, [switch]$Sites)
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$web = 8131; $prof = Join-Path $env:TEMP "browser-appearance-$PID"; $look = "$prof-look.txt"; $pic = "$prof.png"; $script:wrong = 0
$server = Start-Process node -ArgumentList "`"$PSScriptRoot\pages\daily.mjs`"", $web -PassThru -WindowStyle Hidden
$env:BROWSER_TEST_LOOK = $look; Set-Content $look 'light'
New-Item -ItemType Directory "$prof\Blocking\lists" | Out-Null
foreach ($f in 'easylist', 'easyprivacy', 'warnings') { Set-Content "$prof\Blocking\lists\$f.txt" "[Adblock Plus 2.0]`n||adhost.localhost^" }
# Average brightness of part of a picture, given in parts of its size.
function Bright($file, $x0, $y0, $x1, $y1) { $b = [Drawing.Bitmap]::FromFile($file); $n = 0; $sum = 0.0
    for ($i = 0; $i -lt 30; $i++) { for ($j = 0; $j -lt 30; $j++) { $sum += 255 * $b.GetPixel([int]($b.Width * ($x0 + ($x1 - $x0) * $i / 30)), [int]($b.Height * ($y0 + ($y1 - $y0) * $j / 30))).GetBrightness(); $n++ } }; $b.Dispose(); [int]($sum / $n) }
function Page { Save-Window $p.MainWindowHandle $pic; Bright $pic 0.02 0.2 0.95 0.95 }
function Bar { Save-Window $p.MainWindowHandle $pic; Bright $pic 0.3 0.01 0.8 0.04 }
function Menu { $r = New-Object Win+RECT; [void][Win]::GetClientRect($p.MainWindowHandle, [ref]$r); $s = [Win]::GetDpiForWindow($p.MainWindowHandle) / 96
    Click-At $p ($r.R / $s - 24) 62; Start-Sleep -Milliseconds 600; $m = Get-Popups $p | Where-Object { $_.Class -eq '#32768' } | Select-Object -First 1
    Save-Window $m.Handle $pic; if ($Shots) { Copy-Item $pic "$Shots\menu.png" -Force }; $got = Bright $pic 0.1 0.05 0.9 0.95; [void][Win]::PostMessage($p.MainWindowHandle, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 400; $got }
function Choose([int]$n) { if (-not (Get-Popups $p | Where-Object { $_.Class -eq 'BrowserSettings' })) { Send-Shortcut $p 0xBC ctrl; Start-Sleep 1 }
    $w = (Get-Popups $p | Where-Object { $_.Class -eq 'BrowserSettings' }).Handle; $b = [IntPtr]::Zero; foreach ($i in 0..$n) { $b = [Win]::FindWindowEx($w, $b, 'BUTTON', [NullString]::Value) }
    [void][Win]::PostMessage($b, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 1; [void][Win]::PostMessage($w, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 1 }
function Check($what, $got, $dark) { $ok = if ($dark) { $got -lt 90 } else { $got -gt 180 }; if (-not $ok) { $script:wrong++ }; '{0,-60} {1,4}  {2}' -f $what, $got, $(if ($ok) { 'ok' } else { 'WRONG' }) }
$p = Start-Browser $prof "http://one.localhost:$web/"; Start-Sleep 4
try {
    Check 'System, Windows light: window' (Bar) $false; Check 'page' (Page) $false; Check 'menu' (Menu) $false
    Choose 2
    Check 'Dark: window' (Bar) $true; Check 'page with no dark look' (Page) $true; Check 'menu' (Menu) $true
    Open-Address $p "http://one.localhost:$web/says-dark"; Start-Sleep 3
    Check 'page that claims a dark look but is light' (Page) $true
    if ($Sites) { foreach ($u in 'https://www.youtube.com/results?search_query=rust', 'https://github.com/servo/servo', 'https://en.wikipedia.org/wiki/Rust', 'https://www.google.com/search?q=rust', 'https://www.bbc.com/news', 'https://stackoverflow.com/questions', 'https://www.w3schools.com/html/', 'https://www.daraz.pk/') {
        Open-Address $p $u; Start-Sleep 9; $name = ([uri]$u).Host; Check $name (Page) $true; if ($Shots) { Save-Window $p.MainWindowHandle "$Shots\$name.png" } } }
    Open-Address $p "http://one.localhost:$web/"; Start-Sleep 2; Choose 1
    Check 'Light: window' (Bar) $false; Check 'page' (Page) $false; Check 'menu' (Menu) $false
    Choose 2; Close-Browser $p; Start-Sleep 2; $p = Start-Browser $prof "http://one.localhost:$web/"; Start-Sleep 4
    Check 'Dark after a restart: window' (Bar) $true; Check 'page' (Page) $true
    Choose 0; Check 'System again: window' (Bar) $false
    "$script:wrong wrong"
} finally { if (-not $p.HasExited) { Close-Browser $p }; if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; Stop-Process -Id $server.Id; Start-Sleep 2
    Remove-Item $prof, $look, $pic -Recurse -Force -ErrorAction SilentlyContinue; $env:BROWSER_TEST_LOOK = $null }
