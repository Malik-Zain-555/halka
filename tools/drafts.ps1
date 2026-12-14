# Types into every case in pages\drafts.html and checks whether the browser thinks there is a draft to lose.
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$port = 9341; $cdp = "$PSScriptRoot\cdp.mjs"; $prof = Join-Path $env:TEMP "browser-drafts-$PID"
$page = 'file:///' + ("$PSScriptRoot\pages\drafts.html" -replace '\\', '/' -replace ' ', '%20')
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$port"
$p = Start-Browser $prof $page; $failed = 0; Start-Sleep 2
try {
    foreach ($name in (node $cdp $port drafts.html eval 'test.names.join()') -split ',') {
        node $cdp $port drafts.html eval "location.search = '?$name'" | Out-Null; Start-Sleep -Milliseconds 500
        node $cdp $port drafts.html eval 'test.focus()' | Out-Null
        node $cdp $port drafts.html type (node $cdp $port drafts.html eval 'test.text')
        $got, $want = (node $cdp $port drafts.html eval 'test.answer().then(a => a + String.fromCharCode(44) + test.ask)') -split ','
        $ok = $got -eq $want; if (-not $ok) { $failed++ }
        '{0,-16} asks: {1,-6} should: {2,-6} {3}' -f $name, $got, $want, $(if ($ok) { 'ok' } else { 'WRONG' })
    }
    "$failed wrong"
} finally { if (-not $p.HasExited) { Stop-Process -Id $p.Id }; Start-Sleep 2; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue; $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null }
