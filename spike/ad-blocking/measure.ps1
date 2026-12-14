# Compares ways of blocking ads. Needs a build of this branch, the lists, and the converted rules (convert.mjs).
param([string]$Exe, [string]$Lists, [string]$Rules, [string[]]$Modes = @('off','strict','hook','adblock','rules'), [int]$Runs = 1, [switch]$CostOnly, [switch]$SitesOnly, [string[]]$Sites, [string]$Shots)
$ErrorActionPreference = 'Stop'; . "$PSScriptRoot\..\..\tools\drive.ps1"; $cdp = "$PSScriptRoot\..\..\tools\cdp.mjs"; $port = 9381
if (-not $Sites) { $Sites = 'https://www.bbc.com/news', 'https://www.theguardian.com/international', 'https://edition.cnn.com/', 'https://www.dawn.com/', 'https://www.forbes.com/', 'https://www.speedtest.net/' }
$env:BROWSER_EXE = $Exe; $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$port"; $env:BROWSER_BLOCK_LISTS = $Lists; $env:BROWSER_BLOCK_RULES = $Rules
$log = Join-Path $env:TEMP "block-$PID.txt"; $env:BROWSER_BLOCK_LOG = $log; $count = Join-Path $env:TEMP "block-$PID.js"
Set-Content $count '(()=>{const r=performance.getEntriesByType("resource"),n=performance.getEntriesByType("navigation")[0];return r.length+" "+Math.round(n.loadEventEnd)+" "+Math.round(r.concat(n).reduce((s,e)=>s+(e.transferSize||0),0)/1024)})()'
function Tree { @($p.Id) + @(Get-EngineProcs $p | ForEach-Object ProcessId) }
foreach ($run in 1..$Runs) { foreach ($mode in $(if ($run % 2) { $Modes } else { $Modes[($Modes.Count - 1)..0] })) {
    $env:BROWSER_BLOCK = $mode; $prof = Join-Path $env:TEMP "block-$PID-$mode"; Remove-Item $log -ErrorAction SilentlyContinue
    if (-not $SitesOnly) {
        $site = Start-Process node -ArgumentList "`"$PSScriptRoot\cost.mjs`"" -PassThru -WindowStyle Hidden; $p = Start-Browser $prof 'http://localhost:8950/'
        try { Start-Sleep 6; "{0,-8} {1}" -f $mode, (node $cdp $port localhost:8950 eval "@$PSScriptRoot\cost.js") } finally { Close-Browser $p; Stop-Process -Id $site.Id; Start-Sleep 2; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue }
        if (Test-Path $log) { Get-Content $log | Select-Object -First 1 | ForEach-Object { "         $_" } }
    }
    if (-not $CostOnly) {
        Remove-Item $log -ErrorAction SilentlyContinue; $p = Start-Browser $prof 'https://example.com/'; $peak = @{}
        try {
            Start-Sleep 6; $n = 0; $lines = @()
            foreach ($s in $Sites) {
                Start-Process $Exe -ArgumentList '--profile', "`"$prof`"", $s -Wait; Start-Sleep 14; $n++
                $part = ([uri]$s).Host -replace '^(www|edition)\.', ''
                $lines += "{0}={1}" -f $part, (node $cdp $port $part eval "@$count")
                if ($Shots) { Save-Shot $p "$Shots\$mode-$part.png" }
            }
            $ids = Tree; $cpu = (Get-Process -Id $ids -ErrorAction SilentlyContinue | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum
            $mem = (Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess }); $own = $mem | Where-Object IDProcess -eq $p.Id
            $commit = (Get-Process -Id $ids -ErrorAction SilentlyContinue | Measure-Object PrivateMemorySize64 -Sum).Sum
            '{0,-8} {1,5:N0} MB physical {2,5:N0} MB committed  {3,3} processes  cpu {4,5:N1} s  own process {5:N0} MB' -f $mode, (($mem | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB), ($commit / 1MB), $ids.Count, $cpu, ($own.WorkingSetPrivate / 1MB)
            "         requests, load ms, KB: " + ($lines -join '; ')
            if (Test-Path $log) { "         " + ((Get-Content $log)[0, -1] -join ' / ') }
        } finally { Close-Browser $p; if (-not $p.HasExited) { Stop-Process -Id $p.Id }; Start-Sleep 4; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue }
    }
} }
Remove-Item $log, $count -ErrorAction SilentlyContinue
