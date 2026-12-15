# Makes packaging\icon.png and packaging\icon.ico from packaging\icon.svg. Run it after changing the logo.
# Edge draws the picture; nothing has to be installed.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$dir = (Resolve-Path (Join-Path $PSScriptRoot '..\packaging')).Path
$tmp = Join-Path ([IO.Path]::GetTempPath()) "halka-icon-$PID"; New-Item -ItemType Directory $tmp | Out-Null
try {
    $svg = [IO.File]::ReadAllText("$dir\icon.svg") -replace '<svg ', '<svg width="1024" height="1024" style="display:block" '
    [IO.File]::WriteAllText("$tmp\icon.html", "<body style='margin:0'>$svg")
    $edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
    $a = '--headless', '--disable-gpu', "--user-data-dir=`"$tmp\edge`"", '--default-background-color=00000000', '--force-device-scale-factor=1',
        '--window-size=1024,1024', "--screenshot=`"$tmp\big.png`"", "`"file:///$($tmp -replace '\\', '/')/icon.html`""
    Start-Process $edge $a -Wait
    $big = [Drawing.Bitmap]::FromFile("$tmp\big.png")
    $images = foreach ($n in 16, 20, 24, 32, 40, 48, 64, 128, 256) {
        $b = New-Object Drawing.Bitmap $n, $n, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $g = [Drawing.Graphics]::FromImage($b); $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'
        $g.DrawImage($big, (New-Object Drawing.Rectangle 0, 0, $n, $n)); $g.Dispose()
        $m = New-Object IO.MemoryStream
        if ($n -eq 256) { $b.Save("$dir\icon.png"); $b.Save($m, [Drawing.Imaging.ImageFormat]::Png) }
        else {
            # A bitmap without file header, twice as high because an (empty) mask follows it, rows from the bottom up.
            $w = New-Object IO.BinaryWriter $m
            $w.Write([int]40); $w.Write([int]$n); $w.Write([int]($n * 2)); $w.Write([int16]1); $w.Write([int16]32); 1..6 | ForEach-Object { $w.Write([int]0) }
            for ($y = $n - 1; $y -ge 0; $y--) { for ($x = 0; $x -lt $n; $x++) { $w.Write($b.GetPixel($x, $y).ToArgb()) } }
            $w.Write((New-Object byte[] ([int]([Math]::Ceiling($n / 32) * 4) * $n)))
        }
        $b.Dispose(); [pscustomobject]@{ Size = $n; Bytes = $m.ToArray() }
    }
    $big.Dispose()
    $out = New-Object IO.BinaryWriter ([IO.File]::Create("$dir\icon.ico"))
    $out.Write([int16]0); $out.Write([int16]1); $out.Write([int16]$images.Count); $at = 6 + 16 * $images.Count
    foreach ($i in $images) {
        $s = [byte]($i.Size % 256)
        $out.Write($s); $out.Write($s); $out.Write([int16]0); $out.Write([int16]1); $out.Write([int16]32); $out.Write([int]$i.Bytes.Length); $out.Write([int]$at)
        $at += $i.Bytes.Length
    }
    foreach ($i in $images) { $out.Write([byte[]]$i.Bytes) }
    $out.Close()
} finally { Start-Sleep 1; Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue }
