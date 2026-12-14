# Opens the same sites, one after another, in two builds of this browser and in Edge, then compares
# the memory of each whole process tree. Every browser gets a fresh temporary profile.
param([string]$Old, [string]$New, [int]$Settle = 60)
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
$sites = 'https://www.google.com/', 'https://www.youtube.com/', 'https://claude.ai/', 'https://chatgpt.com/', 'https://github.com/servo/servo', 'https://en.wikipedia.org/wiki/Web_browser', 'https://www.bbc.com/news', 'https://developer.mozilla.org/en-US/docs/Web/JavaScript'
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
function Measure-Tree([int[]]$roots) {
    $all = Get-CimInstance Win32_Process; $ids = @($roots); do { $n = @($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId); $ids += $n } while ($n)
    $physical = (Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess } | Measure-Object WorkingSetPrivate -Sum).Sum
    $commit = (Get-Process -Id $ids -ErrorAction SilentlyContinue | Measure-Object PrivateMemorySize64 -Sum).Sum
    '{0,5:N0} MB physical  {1,5:N0} MB committed  {2,3} processes' -f ($physical / 1MB), ($commit / 1MB), $ids.Count
}
function Free { [math]::Round((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1KB) }
function Test-Ours($name, $exe) {
    $env:BROWSER_EXE = $exe; $prof = Join-Path $env:TEMP "browser-compare-$PID-$name"; $before = Free
    $p = Start-Browser $prof $sites[0]; Start-Sleep 5
    try {
        # Each later site opens through a second launch, which needs no keyboard focus.
        foreach ($s in $sites[1..7]) { Start-Process $exe -ArgumentList '--profile', "`"$prof`"", $s -Wait; Start-Sleep 7 }
        "$name after 10 s : $(Measure-Tree $p.Id)"; Start-Sleep $Settle; "$name after $Settle s : $(Measure-Tree $p.Id)   (free: $before -> $(Free) MB)"
    } finally { Close-Browser $p; Start-Sleep 4; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue }
}
function Test-Edge {
    $prof = Join-Path $env:TEMP "browser-compare-$PID-edge"; $before = Free; $a = "--user-data-dir=`"$prof`"", '--no-first-run', '--no-default-browser-check'
    $p = Start-Process $edge -ArgumentList ($a + $sites[0]) -PassThru; Start-Sleep 5
    try {
        foreach ($s in $sites[1..7]) { Start-Process $edge -ArgumentList ($a + $s); Start-Sleep 7 }
        "Edge after 10 s : $(Measure-Tree $p.Id)"; Start-Sleep $Settle; "Edge after $Settle s : $(Measure-Tree $p.Id)   (free: $before -> $(Free) MB)"
    } finally { Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like "*$prof*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }; Start-Sleep 3; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue }
}
if ($Old) { Test-Ours 'old' $Old }
Test-Ours 'new' $New
Test-Edge
