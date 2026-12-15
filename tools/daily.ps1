# Checks downloads, zoom, permissions, find, settings and changed shortcuts in the real window, on local pages.
# Uses posted messages only; the user's keyboard and mouse stay free. Pass a folder to keep pictures in it.
param([string]$Shots)
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$port = 9343; $web = 8126; $cdp = "$PSScriptRoot\cdp.mjs"; $prof = Join-Path $env:TEMP "browser-daily-$PID"
$exe = if ($env:BROWSER_EXE) { $env:BROWSER_EXE } else { Join-Path $PSScriptRoot '..\target\release\browser.exe' }
$server = Start-Process node -ArgumentList "`"$PSScriptRoot\pages\daily.mjs`"", $web -PassThru -WindowStyle Hidden
$script:wrong = 0
function Check($what, $got, $want) { $ok = "$got" -eq "$want"; if (-not $ok) { $script:wrong++ }; '{0,-72} {1}' -f $what, $(if ($ok) { 'ok' } else { "WRONG: $got, not $want" }) }
function Ask($page, $js) { node $cdp $port $page eval $js }
function Shot($name) { if ($Shots) { Save-Windows $p "$Shots\$name" } }
function Start-Again($url) { $script:p = Start-Browser $prof $url; Start-Sleep 4 }
function Stop-It { Close-Browser $p; if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; Start-Sleep 2 }
# The bar above the page: 'Allow' and 'Block' are measured from the right edge.
function Click-Bar($fromRight) { $r = New-Object Win+RECT; [void][Win]::GetClientRect($p.MainWindowHandle, [ref]$r); $s = [Win]::GetDpiForWindow($p.MainWindowHandle) / 96; Click-At $p ($r.R / $s - $fromRight) 138; Start-Sleep -Milliseconds 700 }
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$port"
New-Item -ItemType Directory "$prof\Blocking\lists" | Out-Null
foreach ($f in 'easylist', 'easyprivacy', 'warnings') { Set-Content "$prof\Blocking\lists\$f.txt" "[Adblock Plus 2.0]`n||adhost.localhost^" }
$saved = Join-Path $env:USERPROFILE 'Downloads'; $mine = "browser-check-$PID"
Start-Again "http://one.localhost:$web/"
try {
    $zoom = { [double](Ask 'one.' 'devicePixelRatio') }; $usual = & $zoom
    Send-Shortcut $p 0xBB ctrl; Send-Shortcut $p 0xBB ctrl
    Check 'Ctrl+plus twice makes the page 125%' ([math]::Round((& $zoom) / $usual, 2)) 1.25
    Open-Address $p "http://two.localhost:$web/"; Start-Sleep 2
    Check 'another site keeps its usual size' ([double](Ask 'two.' 'devicePixelRatio') / $usual) 1
    Open-Address $p "http://one.localhost:$web/?again"; Start-Sleep 2
    Check 'coming back gives 125% again' ([math]::Round((& $zoom) / $usual, 2)) 1.25
    Shot 'zoom'

    Check 'a page has no say before it asks' (Ask 'one.' 'navigator.permissions.query({name:String.fromCharCode(103,101,111)+`location`}).then(r=>r.state)') 'prompt'
    $tall = [int](Ask 'one.' 'innerHeight')
    Ask 'one.' 'window.said=null;void Notification.requestPermission().then(r=>{window.said=r})' | Out-Null; Start-Sleep 1
    Check 'asking opens the bar' ([int](Ask 'one.' 'innerHeight') -lt $tall) True
    Shot 'permission'; Click-Bar 23
    Check 'the cross refuses' (Ask 'one.' 'window.said') 'denied'
    Check 'and is not remembered' (Ask 'one.' 'Notification.permission') 'default'
    Ask 'one.' 'window.said=null;void Notification.requestPermission().then(r=>{window.said=r})' | Out-Null; Start-Sleep 1; Click-Bar 80
    Check 'Allow allows' (Ask 'one.' 'window.said') 'granted'
    Open-Address $p "http://two.localhost:$web/"; Start-Sleep 2
    Ask 'two.' 'window.said=null;void Notification.requestPermission().then(r=>{window.said=r})' | Out-Null; Start-Sleep 1
    Send-Shortcut $p 0x41 alt,shift; Start-Sleep -Milliseconds 500; Shot 'answer'
    foreach ($k in [int][char]'B') { [void][Win]::PostMessage($p.MainWindowHandle, 0x100, [IntPtr]$k, [IntPtr]::Zero); [void][Win]::PostMessage($p.MainWindowHandle, 0x102, [IntPtr]$k, [IntPtr]::Zero) }; Start-Sleep 1
    Check 'the bar can be answered from the keyboard' (Ask 'two.' 'window.said') 'denied'
    Check 'and that answer is remembered' (Ask 'two.' 'Notification.permission') 'denied'
    Open-Address $p "http://one.localhost:$web/?again"; Start-Sleep 2
    Ask 'one.' 'window.said=null;void navigator.clipboard.readText().then(()=>{window.said=`read`},e=>{window.said=e.name})' | Out-Null
    Open-Address $p "http://one.localhost:$web/?moved"; Start-Sleep 2
    Check 'leaving the page takes its question away' ([int](Ask 'one.' 'innerHeight')) $tall
    Check 'what was allowed stays allowed' (Ask 'one.' 'Notification.permission') 'granted'
    Check 'but not for another site' (Ask 'one.' 'fetch(`/x`).then(()=>location.host.startsWith(`one.`))') 'true'

    Ask 'one.' 'window.said=null;void navigator.requestMIDIAccess({sysex:true}).then(()=>{window.said=`granted`},e=>{window.said=e.name})' | Out-Null; Start-Sleep 2; Click-Bar 80; Start-Sleep 1
    Check 'another permission is granted on its own' (Ask 'one.' 'window.said') 'granted'
    Open-Address $p "http://two.localhost:$web/holds"; Start-Sleep 2
    Check 'the same site inside another page has to ask again' ("$([int](Ask 'two.' 'innerHeight') -lt [int]($tall * 1.25) - 20) $(Ask 'two.' 'window.said||0')") 'True 0'
    Shot 'inside'; Click-Bar 145; Start-Sleep 1; Check 'and can be refused there' (Ask 'two.' 'window.said!==undefined&&window.said!==`granted`') 'true'
    Open-Address $p "http://one.localhost:$web/?back"; Start-Sleep 2
    Ask 'one.' 'window.said=null;void navigator.requestMIDIAccess({sysex:true}).then(()=>{window.said=`granted`},e=>{window.said=e.name})' | Out-Null; Start-Sleep 1
    Check 'without losing it on its own pages' (Ask 'one.' 'window.said') 'granted'

    Send-Shortcut $p 0x46 ctrl; Start-Sleep 1
    Check 'Ctrl+F opens the find bar' (@(Get-Popups $p).Count -ge 1) True
    Shot 'find'; Ask 'one.' 'location.reload()' | Out-Null; Start-Sleep 2

    Ask 'one.' "location.href='/slow/$mine-a.bin'" | Out-Null; Start-Sleep 3
    Check 'a download runs, and its list opens by itself' (@(Get-Popups $p).Count -ge 1) True
    Shot 'download'
    Start-Process $exe -ArgumentList '--profile', "`"$prof`"", "http://two.localhost:$web/" -Wait; Start-Sleep 2
    [void][Win]::PostMessage($p.MainWindowHandle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 2
    $question = Get-Popups $p | Where-Object { $_.Class -eq '#32770' }
    Check 'closing the browser meanwhile asks first' ($question.Text -match 'download is still running') True
    if ($question) { [void][Win]::SendMessage($question.Handle, 0x111, [IntPtr]7, [IntPtr]::Zero) }
    Start-Sleep 1; Check 'and "No" keeps it open' $p.HasExited False
    for ($i = 0; $i -lt 40 -and (Get-Item "$saved\$mine-a.bin" -ErrorAction SilentlyContinue).Length -ne 10485760; $i++) { Start-Sleep -Milliseconds 500 }
    Check 'the download finishes' ((Get-Item "$saved\$mine-a.bin").Length) 10485760

    Send-Shortcut $p 0xBC ctrl; Start-Sleep 1
    $settings = (Get-Popups $p | Where-Object { $_.Class -eq 'BrowserSettings' }).Handle
    Check 'Ctrl+comma opens the settings' ([bool]$settings) True
    Shot 'settings'
    # Row 14 is "Tabs on top or at the side". F8 for it.
    $list = [Win]::FindWindowEx($settings, [IntPtr]::Zero, 'SysListView32', 'Keyboard shortcuts')
    Select-Row $list 14; Start-Sleep -Milliseconds 300
    [void][Win]::PostMessage($settings, 0x111, [IntPtr]47, [IntPtr]::Zero); Start-Sleep -Milliseconds 300
    [void][Win]::PostMessage($list, 0x100, [IntPtr]0x77, [IntPtr]0); Start-Sleep -Milliseconds 500
    Shot 'changed'
    [void][Win]::PostMessage($settings, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 500
    $wide = [int](Ask 'two.' 'innerWidth')
    Send-Shortcut $p 0x42 ctrl; Start-Sleep 1
    Check 'the old keys do nothing any more' ([int](Ask 'two.' 'innerWidth')) $wide
    Send-Shortcut $p 0x77; Start-Sleep 1
    Check 'the new ones work' ([int](Ask 'two.' 'innerWidth') -lt $wide) True

    # The menu for the site: "Notifications", then "Block". Menus take posted keys too.
    Open-Address $p "http://one.localhost:$web/?menu"; Start-Sleep 2
    function Pick-InSiteMenu([string]$keys) { Click-At $p $script:siteX $script:siteY; Start-Sleep -Milliseconds 500
        foreach ($k in $keys.ToCharArray()) { [void][Win]::PostMessage($p.MainWindowHandle, 0x100, [IntPtr][int]$k, [IntPtr]::Zero); [void][Win]::PostMessage($p.MainWindowHandle, 0x102, [IntPtr][int]$k, [IntPtr]::Zero); Start-Sleep -Milliseconds 400 }; Start-Sleep 1 }
    $script:siteX = 180; $script:siteY = 22
    Pick-InSiteMenu 'NB'; Check 'the site menu can take a permission back' (Ask 'one.' 'Notification.permission') 'denied'
    Pick-InSiteMenu 'NL'
    Check 'and give it again' (Ask 'one.' 'Notification.permission') 'granted'

    Stop-It; Start-Again "http://one.localhost:$web/"
    Check 'after a restart: size' ([math]::Round((& $zoom) / $usual, 2)) 1.25
    Check 'after a restart: permission' (Ask 'one.' 'Notification.permission') 'granted'
    $narrow = [int](Ask 'one.' 'innerWidth'); Send-Shortcut $p 0x77; Start-Sleep 1
    Check 'after a restart: keys' ([int](Ask 'one.' 'innerWidth') -ne $narrow) True
    Send-Shortcut $p 0xBC ctrl; Start-Sleep 1
    $settings = (Get-Popups $p | Where-Object { $_.Class -eq 'BrowserSettings' }).Handle
    [void][Win]::PostMessage($settings, 0x111, [IntPtr]51, [IntPtr]::Zero); Start-Sleep 1
    $question = Get-Popups $p | Where-Object { $_.Class -eq '#32770' }
    if ($question) { [void][Win]::SendMessage($question.Handle, 0x111, [IntPtr]6, [IntPtr]::Zero) }; Start-Sleep 1
    Check '"Forget choices for sites": size' ([math]::Round((& $zoom) / $usual, 2)) 1
    Check '"Forget choices for sites": permission' (Ask 'one.' 'Notification.permission') 'default'
    Send-Shortcut $p 0xBB ctrl; Send-Shortcut $p 0x2E ctrl,shift; Start-Sleep 1
    $clear = (Get-Popups $p | Where-Object { $_.Class -eq 'BrowserClear' }).Handle; Shot 'clear'
    # Only the fifth box, for sites: the ticked ones are history and cached files.
    $box = [IntPtr]::Zero; foreach ($want in 0, 0, 0, 0, 1) { $box = [Win]::FindWindowEx($clear, $box, 'BUTTON', [NullString]::Value); [void][Win]::SendMessage($box, 0xF1, [IntPtr]$want, [IntPtr]::Zero) }
    [void][Win]::PostMessage($clear, 0x111, [IntPtr]1, [IntPtr]::Zero); Start-Sleep 2
    Check '"Clear browsing data" can clear choices for sites' ([math]::Round((& $zoom) / $usual, 2)) 1
    $done = Get-Popups $p | Where-Object { $_.Class -eq '#32770' }; Check 'and says so' ($done.Text -match 'was cleared') True
    if ($done) { [void][Win]::SendMessage($done.Handle, 0x111, [IntPtr]2, [IntPtr]::Zero) }; Start-Sleep 1
    "$script:wrong wrong"
} finally {
    Stop-It; Stop-Process -Id $server.Id; Remove-Item "$saved\$mine*" -Force -ErrorAction SilentlyContinue
    Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue; $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null
}
