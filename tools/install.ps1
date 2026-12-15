# Checks installing, updating and removing with dist\Halka-Setup.exe (made by tools\package.ps1), on this PC for real.
# Stops if Halka is already installed, so that it never removes the one in use. -Shots <folder> keeps pictures.
param([string]$Shots)
. "$PSScriptRoot\drive.ps1"
$setup = (Resolve-Path "$PSScriptRoot\..\dist\Halka-Setup.exe").Path
$folder = "$env:LOCALAPPDATA\Programs\Halka"; $exe = "$folder\Halka.exe"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Halka.lnk"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Halka'
if ((Test-Path $folder) -or (Test-Path $link) -or (Test-Path $key)) { throw 'Halka is already installed. Nothing was changed.' }
$prof = Join-Path $env:TEMP "halka-install-$PID"; $wrong = 0; $p = $null
function Check([string]$what, [bool]$ok) { '{0,-70} {1}' -f $what, $(if ($ok) { 'ok' } else { $script:wrong++; 'WRONG' }) }
function Run([string]$file, [string[]]$a) { $r = Start-Process $file $a -PassThru; $null = $r.Handle; if (-not $r.WaitForExit(20000)) { Stop-Process -Id $r.Id -Force; return 'stuck' }; $r.ExitCode }
# Waits for a message of that program, presses a button (1 OK, 2 Cancel, 6 Yes, 7 No) and gives back its text.
function Answer($q, [int]$button, [string]$name) {
    for ($i = 0; $i -lt 50; $i++) {
        $w = [Win]::WindowsOf([uint32[]]@($q.Id)) | Where-Object { [Win]::ClassOf($_) -eq '#32770' } | Select-Object -First 1
        if ($w) { Start-Sleep -Milliseconds 400; $t = [Win]::TextOf($w); if ($Shots) { Save-Window $w "$Shots\$name.png" }
            [void][Win]::PostMessage($w, 0x111, [IntPtr]$button, [IntPtr]::Zero); Start-Sleep -Milliseconds 600; return $t }
        Start-Sleep -Milliseconds 100
    }
    'no message'
}
try {
    $q = Start-Process $setup -PassThru; $t = Answer $q 2 'ask'
    Check 'the installer asks first' ($t -match 'Install Halka \d')
    Check 'Cancel installs nothing' ($q.WaitForExit(5000) -and -not (Test-Path $folder))
    $q = Start-Process $setup -PassThru; [void](Answer $q 1 'ask'); $t = Answer $q 7 'done'
    Check 'OK installs, and offers to open it' ($t -match 'Open it now' -and $q.WaitForExit(5000))
    Check 'the program is the one from the installer' ((Get-FileHash $exe).Hash -eq (Get-FileHash $setup).Hash)
    Check 'the Start menu has it' ((New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -eq $exe)
    $e = Get-ItemProperty $key
    Check 'Installed apps has it' ($e.DisplayName -eq 'Halka' -and $e.DisplayVersion -and $e.UninstallString -eq "`"$exe`" --uninstall" -and $e.EstimatedSize -gt 1000)
    $env:BROWSER_EXE = $exe; $p = Start-Browser $prof 'https://example.com'; Start-Sleep 5
    Check 'the installed program opens a page' ((Get-Title $p) -eq 'Example Domain')
    Check 'removing is refused while it is open' ((Run $exe '--uninstall', '--quiet') -eq 1 -and (Test-Path $exe))
    Check 'updating works while it is open' ((Run $setup '--install', '--quiet') -eq 0 -and (Test-Path $exe) -and -not $p.HasExited)
    Close-Browser $p; Start-Sleep 2
    Check 'it closes normally after that' $p.HasExited
    Check 'another update clears what the first one left' ((Run $setup '--install', '--quiet') -eq 0 -and @(Get-ChildItem $folder).Count -eq 1)
    $q = Start-Process $exe '--uninstall' -PassThru; $t = Answer $q 2 'remove'
    Check 'removing asks first, and says what is kept' ($t -match 'are kept' -and $q.WaitForExit(5000) -and (Test-Path $exe))
    Check 'removing works from the installed program itself' ((Run $exe '--uninstall', '--quiet') -eq 0)
    Check 'program, shortcut and entry are gone' (-not (Test-Path $folder) -and -not (Test-Path $link) -and -not (Test-Path $key))
    Start-Sleep 5
    Check 'nothing is left in the temporary folder' (-not (Get-ChildItem $env:TEMP -Filter 'Halka-*.old'))
} finally {
    if ($p -and -not $p.HasExited) { Close-Browser $p; if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force } }
    if (Test-Path $exe) { [void](Run $exe '--uninstall', '--quiet') }
    Start-Sleep 2; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue; Remove-Item Env:BROWSER_EXE -ErrorAction SilentlyContinue
}
"$wrong wrong"
