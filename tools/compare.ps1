# Opens the same sites, one after another, in this browser (up to two builds) and in Edge, then compares
# memory and processor time of each whole process tree. Every browser gets a fresh temporary profile.
# Processor time is in seconds used during the wait: 60 s of one core would be 60. A new Edge profile does a lot
# of work in its first minutes, so use several -Rounds and compare the later ones.
param([string]$Old, [string]$New, [int]$Settle = 60, [int]$Rounds = 1, [string[]]$Sites, [switch]$NoEdge)
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\drive.ps1"
if (-not $Sites) { $Sites = 'https://www.google.com/', 'https://www.youtube.com/', 'https://claude.ai/', 'https://chatgpt.com/', 'https://github.com/servo/servo', 'https://en.wikipedia.org/wiki/Web_browser', 'https://www.bbc.com/news', 'https://developer.mozilla.org/en-US/docs/Web/JavaScript' }
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
function Measure-Tree([int[]]$ids) {
    $physical = (Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess } | Measure-Object WorkingSetPrivate -Sum).Sum
    $commit = (Get-Process -Id $ids -ErrorAction SilentlyContinue | Measure-Object PrivateMemorySize64 -Sum).Sum
    '{0,5:N0} MB physical  {1,5:N0} MB committed  {2,3} processes' -f ($physical / 1MB), ($commit / 1MB), $ids.Count
}
function Free { [math]::Round((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1KB) }
# Edge may hand over to another process at start, so its main process is found by its profile folder.
function Get-Tree($p, $prof) {
    $roots = @($p.Id)
    if ($prof) { $roots = @(Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like "*$prof*" -and $_.CommandLine -notlike '*--type=*' } | ForEach-Object ProcessId) }
    @($roots) + @(Get-Descendants $roots | ForEach-Object ProcessId)
}
function Get-Cpu([int[]]$ids) { $t = @{}; Get-Process -Id $ids -ErrorAction SilentlyContinue | ForEach-Object { $t[$_.Id] = $_.TotalProcessorTime.TotalSeconds }; $t }
function Report($name, $p, $prof, $free) {
    $ids = Get-Tree $p $prof
    "$name after loading: $(Measure-Tree $ids)"
    Start-Sleep 5
    foreach ($round in 1..$Rounds) {
        $a = Get-Cpu (Get-Tree $p $prof); Start-Sleep $Settle
        $ids = Get-Tree $p $prof; $b = Get-Cpu $ids
        $used = ($b.Keys | ForEach-Object { $b[$_] - $(if ($a.ContainsKey($_)) { $a[$_] } else { 0 }) } | Measure-Object -Sum).Sum
        $own = if ($prof) { '' } else { ', of which {0:N2} s in our own process' -f ($b[$p.Id] - $a[$p.Id]) }
        "$name after $($Settle * $round) s : $(Measure-Tree $ids)   (free: $free -> $(Free) MB)"
        "$name processor time in this round : {0:N2} s$own" -f $used
    }
}
function Test-Ours($name, $exe) {
    $env:BROWSER_EXE = $exe; $prof = Join-Path $env:TEMP "browser-compare-$PID-$name"; $before = Free
    $p = Start-Browser $prof $Sites[0]; Start-Sleep 5
    try {
        # Each later site opens through a second launch, which needs no keyboard focus.
        foreach ($s in $Sites | Select-Object -Skip 1) { Start-Process $exe -ArgumentList '--profile', "`"$prof`"", $s -Wait; Start-Sleep 7 }
        Start-Sleep 5; Report $name $p $null $before
    } finally { Close-Browser $p; if (-not $p.HasExited) { Stop-Process -Id $p.Id }; Start-Sleep 4; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue }
}
function Test-Edge {
    $prof = Join-Path $env:TEMP "browser-compare-$PID-edge"; $before = Free; $a = "--user-data-dir=`"$prof`"", '--no-first-run', '--no-default-browser-check'
    $p = Start-Process $edge -ArgumentList ($a + $Sites[0]) -PassThru; Start-Sleep 5
    try {
        foreach ($s in $Sites | Select-Object -Skip 1) { Start-Process $edge -ArgumentList ($a + $s); Start-Sleep 7 }
        Start-Sleep 5; Report 'Edge' $p $prof $before
    } finally { Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like "*$prof*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }; Start-Sleep 3; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue }
}
if ($Old) { Test-Ours 'old' $Old }
if ($New) { Test-Ours 'new' $New }
if (-not $NoEdge) { Test-Edge }
