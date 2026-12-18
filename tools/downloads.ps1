# Checks that the downloads button stops when downloads do, with a server that behaves well and badly.
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$web = 8127; $prof = Join-Path $env:TEMP "browser-downloads-$PID"; $mine = "browser-check-$PID"
$saved = Join-Path $env:USERPROFILE 'Downloads'; $log = "$prof-log.txt"
$server = Start-Process node -ArgumentList "`"$PSScriptRoot\pages\downloads.mjs`"", $web -PassThru -WindowStyle Hidden
$script:wrong = 0
function Check($what, $got, $want) { $ok = "$got" -eq "$want"; if (-not $ok) { $script:wrong++ }; '{0,-72} {1}' -f $what, $(if ($ok) { 'ok' } else { "WRONG: $got, not $want" }) }
# What the button showed last: "running/waiting".
function Last { $l = @(Get-Content $log | Where-Object { $_ -match '^Some\(Downloads' })[-1]; if ($l -match 'running: (\d+).*waiting: (\d+)') { "$($Matches[1])/$($Matches[2])" } }
New-Item -ItemType Directory "$prof\Blocking\lists" | Out-Null
foreach ($f in 'easylist', 'easyprivacy', 'warnings') { Set-Content "$prof\Blocking\lists\$f.txt" "[Adblock Plus 2.0]`n||adhost.localhost^" }
$env:BROWSER_TRACE = $log
$p = Start-Browser $prof "http://one.localhost:$web/"; Start-Sleep 4
$site = 0
# A site of its own for each: the engine asks before one site downloads several files.
function Fetch($kind, $name, $seconds) { $script:site++; Open-Address $p "http://s$site.localhost:$web/d/$kind/$mine-$name"; Start-Sleep $seconds }
function Size($name) { (Get-ChildItem "$saved\$mine-$name*" | Where-Object Extension -ne '.crdownload' | Select-Object -First 1).Length }
try {
    Fetch normal a.bin 3; Check 'a download shows as running' (Last) '1/0'
    Start-Sleep 6; Check 'and stops when it is done' "$(Last) $(Size a)" '0/0 4194304'
    Fetch packed b.bin 9; Check 'sent packed' "$(Last) $(Size b)" '0/0 4194304'
    Fetch nosize c.bin 9; Check 'of unknown size' "$(Last) $(Size c)" '0/0 4194304'
    Fetch breaks d.bin 16; Check 'connection broke, started over' "$(Last) $(Size d)" '0/0 4194304'
    Fetch resumes e.bin 12; Check 'connection broke, went on' "$(Last) $(Size e)" '0/0 4194304'
    Fetch normal f.exe 9; Check 'a program that the engine asks about is not running' (Last) '0/1'
    [void][Win]::PostMessage($p.MainWindowHandle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 2
    $question = Get-Popups $p | Where-Object { $_.Class -eq '#32770' }
    Check 'closing then asks about that file' ($question.Text -match 'whether to keep it') True
    if ($question) { [void][Win]::SendMessage($question.Handle, 0x111, [IntPtr]7, [IntPtr]::Zero) }
    Fetch normal g.bin 9; Check 'the next download is not held up by it' "$(Last) $(Size g)" '0/1 4194304'
    Fetch cut h.bin 45; Check 'one that never works is given up' (Last) '0/1'
    "$script:wrong wrong"
} finally {
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; Stop-Process -Id $server.Id; Start-Sleep 2
    Remove-Item "$saved\$mine*" -Force -ErrorAction SilentlyContinue
    Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue; Remove-Item $log -ErrorAction SilentlyContinue; $env:BROWSER_TRACE = $null
}
