# Checks that a click opens only what was clicked, on a local page that tries to open another site in several ways.
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$port = 9345; $web = 8128; $cdp = "$PSScriptRoot\cdp.mjs"; $prof = Join-Path $env:TEMP "browser-popups-$PID"
$server = Start-Process node -ArgumentList "`"$PSScriptRoot\pages\daily.mjs`"", $web -PassThru -WindowStyle Hidden
$script:wrong = 0
function Check($what, $got, $want) { $ok = "$got" -eq "$want"; if (-not $ok) { $script:wrong++ }; '{0,-72} {1}' -f $what, $(if ($ok) { 'ok' } else { "WRONG: '$got', not '$want'" }) }
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$port"
New-Item -ItemType Directory "$prof\Blocking\lists" | Out-Null
foreach ($f in 'easylist', 'easyprivacy', 'warnings') { Set-Content "$prof\Blocking\lists\$f.txt" "[Adblock Plus 2.0]`n||adhost.localhost^" }
$p = Start-Browser $prof "http://clicks.localhost:$web/clicks"; Start-Sleep 4
# Clicks one thing on the page in a tab of its own, then says which pages are open.
function Try-It($id) {
    Open-Address $p "http://clicks.localhost:$web/clicks"; Start-Sleep 2
    node $cdp $port clicks.localhost:$web/clicks click "#$id"; Start-Sleep 3
    $open = @(node $cdp $port list | ForEach-Object { ([uri]($_ -split ' ', 2)[1]) } | ForEach-Object { $_.Host.Split('.')[0] + $_.AbsolutePath } | Sort-Object) -join ' '
    # Back to a single tab.
    for ($i = 0; $i -lt 5 -and @(node $cdp $port list).Count -gt 1; $i++) { Send-Shortcut $p 0x57 ctrl; Start-Sleep 1 }
    $open
}
try {
    Check 'a click on nothing opens nothing' (Try-It 'spot') 'clicks/clicks'
    Check 'a link opens, and what hides behind it does not' (Try-It 'link') 'clicks/clicks other/'
    Check 'a page may open its own pages' (Try-It 'own') 'clicks/clicks clicks/own'
    Check 'an empty window that moves on to another site is closed' (Try-It 'blank') 'clicks/clicks'
    Check 'so is an own page that redirects there' (Try-It 'redirect') 'clicks/clicks'
    Check 'the page itself is not replaced behind a new tab' (Try-It 'under') 'clicks/clicks clicks/own'
    # The label in the address bar, then "Always".
    Open-Address $p "http://clicks.localhost:$web/clicks"; Start-Sleep 2; node $cdp $port clicks.localhost:$web/clicks click '#spot'; Start-Sleep 1
    $r = New-Object Win+RECT; [void][Win]::GetClientRect($p.MainWindowHandle, [ref]$r); $s = [Win]::GetDpiForWindow($p.MainWindowHandle) / 96
    if ($args[0]) { Save-Shot $p $args[0] }
    # Left of the star and the AI Mode button.
    Click-At $p ($r.R / $s - 140 - 84) 62; Start-Sleep -Milliseconds 600
    [void][Win]::PostMessage($p.MainWindowHandle, 0x100, [IntPtr]65, [IntPtr]::Zero); [void][Win]::PostMessage($p.MainWindowHandle, 0x102, [IntPtr]65, [IntPtr]::Zero); Start-Sleep 1
    Check 'unless the user lets this site' (Try-It 'spot') 'clicks/clicks evil/'
    "$script:wrong wrong"
} finally {
    Close-Browser $p; if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; Stop-Process -Id $server.Id; Start-Sleep 2
    Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue; $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null
}
