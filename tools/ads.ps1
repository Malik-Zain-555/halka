# Checks ad blocking on pages that look for it, with a local imitation of a link shortener (pages\shortener.mjs).
# Clicks only with posted messages; the user's keyboard and mouse stay free.
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$port = 9342; $web = 8123; $cdp = "$PSScriptRoot\cdp.mjs"; $prof = Join-Path $env:TEMP "browser-ads-$PID"
$server = Start-Process node -ArgumentList "`"$PSScriptRoot\pages\shortener.mjs`"", $web -PassThru -WindowStyle Hidden
$script:wrong = 0
function Check($what, $got, $want) { $ok = "$got" -eq "$want"; if (-not $ok) { $script:wrong++ }; '{0,-70} {1}' -f $what, $(if ($ok) { 'ok' } else { "WRONG: $got" }) }
function Ask($page, $js) { node $cdp $port $page eval $js }
function Height($page) { [int](Ask $page 'innerHeight') }
function Wait-Blocker($since) { for ($i = 0; $i -lt 80 -and -not ((Test-Path "$prof\Blocking\in-place.txt") -and (Get-Item "$prof\Blocking\in-place.txt").LastWriteTime -gt $since); $i++) { Start-Sleep -Milliseconds 250 }; Start-Sleep 1 }
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$port"
New-Item -ItemType Directory "$prof\Blocking\lists" | Out-Null
# Fresh lists of our own, so nothing is downloaded.
Set-Content "$prof\Blocking\lists\easylist.txt" "[Adblock Plus 2.0]`n||adhost.localhost^`n||adhost.localhost^`$popup`neasy.localhost##h1"
foreach ($f in 'easyprivacy', 'warnings') { Set-Content "$prof\Blocking\lists\$f.txt" '[Adblock Plus 2.0]' }
$p = Start-Browser $prof "http://easy.localhost:$web/article"; Wait-Blocker ([datetime]0)
try {
    $tall = Height 'article'
    Start-Sleep 8; Check 'an article about ad blockers raises no question' (Height 'article') $tall
    Open-Address $p "http://easy.localhost:$web/"; Start-Sleep 4
    Check 'a page that checks for failed requests carries on' (Ask 'easy.' 'state.innerText') 'Continue'
    Check 'a banner that links to an ad server is hidden' (Ask 'easy.' 'getComputedStyle(fake).display') 'none'
    Check 'a part listed for this one site is hidden' (Ask 'easy.' 'getComputedStyle(document.querySelector(String.fromCharCode(104,49))).display') 'none'
    Open-Address $p "http://strict.localhost:$web/"; Start-Sleep 6
    Check 'a part listed for another site is not' (Ask 'strict.' 'getComputedStyle(document.querySelector(String.fromCharCode(104,49))).display') 'block'
    Check 'a stricter page still objects' (Ask 'strict.' 'state.innerText.slice(0,15)') 'Please turn off'
    Check 'and the bar appears' ((Height 'strict.') -eq $tall - 44) True
    if ($args[0]) { Save-Shot $p $args[0] }
    $since = Get-Date; $r = New-Object Win+RECT; [void][Win]::GetClientRect($p.MainWindowHandle, [ref]$r); $s = [Win]::GetDpiForWindow($p.MainWindowHandle) / 96
    Click-At $p ($r.R / $s - 100) (40 + 44 + 32 + 22); Wait-Blocker $since; Start-Sleep 3
    Check '"Allow ads on this site" lets it carry on' (Ask 'strict.' 'state.innerText') 'Continue'
    Check 'with its ads from another server' (Ask 'strict.' 'window.adRan === true') 'true'
    Check 'and the bar is gone' (Height 'strict.') $tall
    Ask 'strict.' 'next.click()' | Out-Null; Start-Sleep 5
    Check 'the next site, on another address, gets a question of its own' ((Height 'other.') -eq $tall - 44) True
    Click-At $p ($r.R / $s - 23) (40 + 44 + 32 + 22); Start-Sleep 1
    Check 'the cross closes it' (Height 'other.') $tall
    Open-Address $p "http://other.localhost:$web/"; Start-Sleep 5
    Check 'and it stays closed for that site' (Height 'other.') $tall
    "$script:wrong wrong"
} finally {
    Close-Browser $p; if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; Stop-Process -Id $server.Id
    Start-Sleep 2; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue; $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null
}
