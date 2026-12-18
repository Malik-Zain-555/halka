# Checks the address bar of Milestone 9 in a real window, on a new profile: well-known sites, site keywords, AI Mode,
# tab search, top sites for the empty bar, and the choice of search engine. Rows are read by stepping through them
# with the arrow keys, which puts each row's address in the bar.
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$web = 8131; $prof = Join-Path $env:TEMP "browser-addressbar-$PID"
$server = Start-Process node -ArgumentList "`"$PSScriptRoot\pages\swipe.mjs`"", $web -PassThru -WindowStyle Hidden
$script:wrong = 0
function Check($what, $got, $want) { $ok = "$got" -eq "$want"; if (-not $ok) { $script:wrong++ }; '{0,-72} {1}' -f $what, $(if ($ok) { 'ok' } else { "WRONG: $got, not $want" }) }
# Types letter by letter, as a person does.
function Type-Text($text) { Send-Shortcut $p 0x4C ctrl; for ($i = 1; $i -le $text.Length; $i++) { Set-Address $p $text.Substring(0, $i); Start-Sleep -Milliseconds 120 }; Start-Sleep 1 }
# The addresses of the first rows, as the arrow keys show them.
function Rows($n) { $seen = @(); for ($i = 0; $i -lt $n; $i++) { Send-Key $p 0x28; Start-Sleep -Milliseconds 150; $seen += Get-Address $p }; Send-Key $p 0x1B; $seen }
function Enter { Send-Key $p 0x0D; Start-Sleep 3 }
# Sites add their own parts to the address once loaded, so only its start counts.
function Opened($want) { $got = Get-Address $p; if ($got.StartsWith($want)) { $want } else { $got } }
function Click-Edit { $e = Get-Edit $p; [void][Win]::PostMessage($e, 0x201, [IntPtr]1, [IntPtr]0x00050005); [void][Win]::PostMessage($e, 0x202, [IntPtr]0, [IntPtr]0x00050005); Start-Sleep 1 }

$p = Start-Browser $prof 'about:blank'; Start-Sleep 4
try {
    [void][Win]::SetForegroundWindow($p.MainWindowHandle)
    Type-Text 'whats'
    Check 'a new profile offers the real WhatsApp Web in the first three rows' ((Rows 3) -contains 'https://web.whatsapp.com/') True
    Send-Key $p 0x1B; Type-Text 'yt lofi'; Enter
    Check 'yt searches YouTube' (Opened 'https://www.youtube.com/results?search_query=lofi') 'https://www.youtube.com/results?search_query=lofi'
    Type-Text 'ai what is rust'; Enter
    Check 'ai asks AI Mode' (Opened 'https://www.google.com/search?udm=50&q=what+is+rust') 'https://www.google.com/search?udm=50&q=what+is+rust'
    Type-Text 'why is the sky blue'; Send-Shortcut $p 0x4B ctrl, shift; Start-Sleep 3
    Check 'Ctrl+Shift+K asks AI Mode about what is typed' (Opened 'https://www.google.com/search?udm=50&q=why+is+the+sky+blue') 'https://www.google.com/search?udm=50&q=why+is+the+sky+blue'

    Open-Address $p "http://one.localhost:$web/one"; Start-Sleep 2
    Send-Shortcut $p 0x54 ctrl; Start-Sleep 1
    Open-Address $p "http://two.localhost:$web/two"; Start-Sleep 2
    Type-Text 'one'
    $rows = Rows 4
    Check 'an open tab is offered' ($rows -contains "http://one.localhost:$web/one") True
    Type-Text 'one'; for ($i = 0; $i -lt 4 -and (Get-Address $p) -ne "http://one.localhost:$web/one"; $i++) { Send-Key $p 0x28; Start-Sleep -Milliseconds 150 }
    Enter
    Check 'and Enter switches to it' ((Get-Title $p) -replace ' .*') one
    Send-Shortcut $p 0x54 ctrl; Start-Sleep 1
    Check 'the other tab kept its page' ((Get-Title $p) -replace ' .*') 'New'
    Click-Edit; Send-Key $p 0x28; Start-Sleep -Milliseconds 300
    Check 'clicking the empty bar offers top sites' ((Get-Address $p) -like 'http*') True
    Send-Key $p 0x1B; Send-Key $p 0x1B

    # The search engine, chosen in the settings.
    Send-Shortcut $p 0xBC ctrl; Start-Sleep 1
    $settings = [Win]::WindowsOf([uint32[]]@($p.Id)) | Where-Object { [Win]::ClassOf($_) -eq 'BrowserSettings' } | Select-Object -First 1
    $layout = [Win]::FindWindowEx($settings, [IntPtr]::Zero, 'COMBOBOX', $null); $engine = [Win]::FindWindowEx($settings, $layout, 'COMBOBOX', $null)
    [void][Win]::SendMessage($engine, 0x14E, [IntPtr]2, [IntPtr]::Zero)
    [void][Win]::SendMessage($settings, 0x111, [IntPtr]((1 -shl 16) -bor 52), $engine)
    Start-Sleep 1; [void][Win]::PostMessage($settings, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 1
    Type-Text 'rust book'; Enter
    Check 'DuckDuckGo searches once chosen' (Opened 'https://duckduckgo.com/?q=rust+book') 'https://duckduckgo.com/?q=rust+book'
    [void](Close-Browser $p); Start-Sleep 2; $p = Start-Browser $prof; Start-Sleep 4
    Type-Text 'rust lang book'; Enter
    Check 'and still after a restart' (Opened 'https://duckduckgo.com/?q=rust+lang+book') 'https://duckduckgo.com/?q=rust+lang+book'
    "$script:wrong wrong"
} finally {
    if (-not $p.HasExited) { [void](Close-Browser $p) }; if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; Stop-Process -Id $server.Id; Start-Sleep 2
    Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue
}
