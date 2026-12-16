# Draws the widget's logos and its Game Bar icon: a white cross with a dark edge.
param([string]$Root = (Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)))
Add-Type -AssemblyName System.Drawing

# w x h image; the cross is sized from the shorter side. Dark background, or transparent.
function New-Cross([string]$path, [int]$w, [int]$h, [bool]$transparent) {
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    if ($transparent) { $g.Clear([System.Drawing.Color]::Transparent) } else { $g.Clear([System.Drawing.Color]::FromArgb(255, 22, 22, 24)) }
    $n = [Math]::Min($w, $h); if (-not $transparent) { $n = [Math]::Floor($n * 0.7) }
    $cx = [Math]::Floor($w / 2); $cy = [Math]::Floor($h / 2)
    $t = [Math]::Max(2, [Math]::Floor($n / 8)); $arm = [Math]::Floor($n * 5 / 16); $gap = [Math]::Floor($n / 8)
    $edge = [Math]::Max(1, [Math]::Floor($n / 32))
    $a = -[Math]::Floor($t / 2)
    $arms = @(@(($cx + $gap), ($cy + $a), $arm, $t), @(($cx - $gap - $arm), ($cy + $a), $arm, $t), @(($cx + $a), ($cy + $gap), $t, $arm), @(($cx + $a), ($cy - $gap - $arm), $t, $arm))
    $dark = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 32, 32, 32))
    $color = if ($transparent) { [System.Drawing.Color]::White } else { [System.Drawing.Color]::FromArgb(255, 61, 222, 204) }
    $fill = New-Object System.Drawing.SolidBrush $color
    foreach ($r in $arms) { $g.FillRectangle($dark, [float]($r[0] - $edge), [float]($r[1] - $edge), [float]($r[2] + 2 * $edge), [float]($r[3] + 2 * $edge)) }
    foreach ($r in $arms) { $g.FillRectangle($fill, [float]$r[0], [float]$r[1], [float]$r[2], [float]$r[3]) }
    $g.Dispose()
    New-Item -ItemType Directory -Force (Split-Path -Parent $path) | Out-Null
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}

$assets = Join-Path $Root "Widget\Assets"
New-Cross "$assets\Square150x150Logo.png" 150 150 $false
New-Cross "$assets\Square44x44Logo.png" 44 44 $false
New-Cross "$assets\StoreLogo.png" 50 50 $false
New-Cross "$assets\Wide310x150Logo.png" 310 150 $false
New-Cross "$assets\SplashScreen.png" 620 300 $false
# Game Bar looks for the widget icon in <PublicFolder>\Icons
$icons = Join-Path $Root "Widget\Crosshair\Icons"
foreach ($n in 16, 20, 24, 32, 44, 256) { New-Cross "$icons\icon.targetsize-$n.png" $n $n $true }
"Assets written."
