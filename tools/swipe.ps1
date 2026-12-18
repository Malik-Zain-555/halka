# Checks swiping with two fingers where the engine can't help: in tabs that were restored, so that only Halka knows
# the pages before. The engine's own swipe can't be imitated; here wheel events like a touchpad's are sent to the page.
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$port = 9345; $web = 8128; $cdp = "$PSScriptRoot\cdp.mjs"; $prof = Join-Path $env:TEMP "browser-swipe-$PID"
$server = Start-Process node -ArgumentList "`"$PSScriptRoot\pages\swipe.mjs`"", $web -PassThru -WindowStyle Hidden
$script:wrong = 0
function Check($what, $got, $want) { $ok = "$got" -eq "$want"; if (-not $ok) { $script:wrong++ }; '{0,-72} {1}' -f $what, $(if ($ok) { 'ok' } else { "WRONG: $got, not $want" }) }
function Go($url) { Open-Address $p "http://one.localhost:$web/$url"; Start-Sleep 2 }
# Left as with a touchpad: below zero goes back. 20 small steps.
function Swipe($dx, $dy = 0, $times = 20) { node $cdp $port one. wheel "$dx,$dy,$times" | Out-Null; Start-Sleep 2 }
function Where-Now { (Get-Title $p) -replace ' .*' }
function Restart { [void](Close-Browser $p); if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; Start-Sleep 2; $script:p = Start-Browser $prof; Start-Sleep 4 }
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$port"
New-Item -ItemType Directory "$prof\Blocking\lists" | Out-Null
foreach ($f in 'easylist', 'easyprivacy', 'warnings') { Set-Content "$prof\Blocking\lists\$f.txt" "[Adblock Plus 2.0]`n||adhost.localhost^" }
$p = Start-Browser $prof "http://one.localhost:$web/one"; Start-Sleep 4
try {
    Go two; Go wide; Go takes; Restart
    Check 'the tab is restored' (Where-Now) takes
    Swipe -23; Check 'a page that uses the wheel itself keeps it' (Where-Now) takes
    Click-Nav $p 0; Start-Sleep 2; Check 'the back button works' (Where-Now) wide
    Swipe 23; Check 'a table that can scroll on scrolls' "$(Where-Now) $([int](node $cdp $port one. eval 'box.scrollLeft') -gt 100)" 'wide True'
    Swipe -23 0 40; Check 'and scrolls back without leaving the page' "$(Where-Now) $(node $cdp $port one. eval 'box.scrollLeft')" 'wide 0'
    Swipe -23; Check 'at its end, a new swipe goes back' (Where-Now) two
    Swipe -3 -23; Check 'scrolling down a bit askew does nothing' (Where-Now) two
    Swipe -23 0 4; Check 'a short touch does nothing' (Where-Now) two
    Swipe -120; Check 'a mouse wheel that tilts does nothing' (Where-Now) two
    Swipe -23; Check 'swiping goes back' (Where-Now) one
    Swipe -23; Check 'and stops at the first page' (Where-Now) one
    Swipe 23; Check 'the other way goes forward' (Where-Now) two
    Go two; Go one; Swipe -23; Check 'pages the engine knows are left to its own swipe' (Where-Now) one
    Check 'pages see nothing of it' (node $cdp $port one. eval "Object.getOwnPropertyNames(window).filter(n=>/swipe/i.test(n)).length") 0
    "$script:wrong wrong"
} finally {
    if (-not $p.HasExited) { [void](Close-Browser $p) }; if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; Stop-Process -Id $server.Id; Start-Sleep 2
    Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue; $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null
}
