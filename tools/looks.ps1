# Pictures of every window in light and dark and at 150%, and a check that open pages follow when Windows switches.
# Windows' own settings aren't touched: the browser is told to read them from a file (see ui\src\platform\theme.rs).
param([Parameter(Mandatory)][string]$Shots, [int]$Dpi = 144)
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$port = 9344; $web = 8127; $cdp = "$PSScriptRoot\cdp.mjs"; $prof = Join-Path $env:TEMP "browser-looks-$PID"; $look = "$prof-look.txt"
$server = Start-Process node -ArgumentList "`"$PSScriptRoot\pages\daily.mjs`"", $web -PassThru -WindowStyle Hidden
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$port"; $env:BROWSER_TEST_LOOK = $look; $env:BROWSER_TEST_DPI = $Dpi
New-Item -ItemType Directory "$prof\Blocking\lists" | Out-Null
foreach ($f in 'easylist', 'easyprivacy', 'warnings') { Set-Content "$prof\Blocking\lists\$f.txt" "[Adblock Plus 2.0]`n||adhost.localhost^" }
Set-Content $look 'light'; $p = Start-Browser $prof "http://one.localhost:$web/"; Start-Sleep 4
function Prefers { node $cdp $port one. eval 'matchMedia(`(prefers-color-scheme: dark)`).matches + ` ` + getComputedStyle(document.body).backgroundColor' }
try {
    "started light, page prefers dark: $(Prefers)"
    node $cdp $port one. eval 'void Notification.requestPermission()' | Out-Null
    Send-Shortcut $p 0xBB ctrl
    foreach ($now in 'light', 'dark') {
        Set-Content $look $now; [void][Win]::SendMessage($p.MainWindowHandle, 0x1A, [IntPtr]::Zero, 'ImmersiveColorSet'); Start-Sleep 1
        "switched to ${now}, page prefers dark: $(Prefers)"
        # Settings, history, clear data, monitor.
        foreach ($k in @(0xBC, 'ctrl'), @(0x48, 'ctrl'), @(0x2E, 'ctrl,shift'), @(0x1B, 'shift')) {
            Send-Shortcut $p $k[0] ($k[1] -split ','); Start-Sleep -Milliseconds 600 }
        Save-Window $p.MainWindowHandle "$Shots\$now-main.png"
        foreach ($w in Get-Popups $p) { if ($w.Class -like 'Browser*') { Save-Window $w.Handle "$Shots\$now-$($w.Class).png"; [void][Win]::PostMessage($w.Handle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) } }
        Start-Sleep -Milliseconds 500
        # The menu for the site.
        $s = $Dpi / 96; $at = [IntPtr](([int](62 * $s) -shl 16) -bor [int](180 * $s))
        [void][Win]::PostMessage($p.MainWindowHandle, 0x201, [IntPtr]1, $at); [void][Win]::PostMessage($p.MainWindowHandle, 0x202, [IntPtr]0, $at); Start-Sleep 1
        foreach ($w in Get-Popups $p) { if ($w.Class -eq '#32768') { Save-Window $w.Handle "$Shots\$now-site-menu.png" } }
        [void][Win]::PostMessage($p.MainWindowHandle, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 400
    }
} finally {
    Close-Browser $p; if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; Stop-Process -Id $server.Id; Start-Sleep 2
    Remove-Item $prof, $look -Recurse -Force -ErrorAction SilentlyContinue; $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $env:BROWSER_TEST_LOOK = $env:BROWSER_TEST_DPI = $null
}
