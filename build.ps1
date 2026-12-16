# Builds Crosshair R:
#   Widget\bin\Layout\   - the Game Bar widget (C++/WinRT), unpacked
#   bin\CrosshairR.exe   - the app (Rust). The widget is packed inside it, so this one file is all a user needs:
#                          its menu installs the widget (More > Install the Game Bar widget).
# Needs: Rust (rustup.rs) and Visual Studio with "Desktop development with C++" and the
# "Universal Windows Platform tools" C++ component. -NoWidget skips the widget (uses the last one built).
param([switch]$NoWidget)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path

if (-not $NoWidget) {
    # 1. Icons
    if (-not (Test-Path "$root\Widget\Assets\Square150x150Logo.png")) { & "$root\tools\make-assets.ps1" -Root $root }

    # 2. NuGet packages for the widget (C++/WinRT and the Game Bar SDK), unpacked into .\packages
    function Get-Package($id, $version) {
        $dir = "$root\packages\$id.$version"
        if (Test-Path $dir) { return }
        New-Item -ItemType Directory -Force "$root\packages" | Out-Null
        $zip = "$root\packages\$id.$version.zip"
        "Downloading $id $version"
        Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/$($id.ToLower())/$version/$($id.ToLower()).$version.nupkg" -OutFile $zip -UseBasicParsing
        Expand-Archive $zip $dir -Force
        Remove-Item $zip
    }
    Get-Package "Microsoft.Windows.CppWinRT" "2.0.250303.1"
    Get-Package "Microsoft.Gaming.XboxGameBar" "7.2.240903001"

    # 3. Widget
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $msbuild = & $vswhere -latest -prerelease -requires Microsoft.Component.MSBuild -find "MSBuild\**\Bin\MSBuild.exe" | Select-Object -First 1
    if (-not $msbuild) { throw "MSBuild not found - install Visual Studio" }
    & $msbuild "$root\Widget\CrosshairWidget.vcxproj" /m /nologo /v:minimal /nr:false `
        /p:Configuration=Release /p:Platform=x64 /p:AppxBundle=Never
    if ($LASTEXITCODE -ne 0) { throw "Widget build failed" }

    # 4. Unpack the .msix into a plain folder: the app registers that folder (no signing certificate needed).
    $msix = Get-ChildItem "$root\Widget\AppPackages" -Recurse -Filter "CrosshairWidget_*_x64.msix" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $msix) { throw "Built widget package not found" }
    $makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" | Sort-Object FullName -Descending | Select-Object -First 1
    $layout = "$root\Widget\bin\Layout"
    if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
    & $makeappx.FullName unpack /p $msix.FullName /d $layout /o | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Unpacking the widget package failed" }
    # The C++ runtime the widget needs, for PCs that don't have it yet (most do): packed into the app too.
    $vclibs = Get-ChildItem $msix.Directory.FullName -Recurse -Filter "Microsoft.VCLibs.x64.14.00.appx" | Select-Object -First 1
    if ($vclibs) { Copy-Item $vclibs.FullName "$root\Widget\bin\Microsoft.VCLibs.x64.14.00.appx" -Force }
    "Built the widget -> $layout"
}
if (-not (Test-Path "$root\Widget\bin\Layout\AppxManifest.xml")) { throw "No widget built yet - run without -NoWidget." }

# 5. The app, with the widget packed in (build.rs)
$cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
if (-not $cargo) { $cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe" }
if (-not (Test-Path $cargo)) { throw "Rust not found - install it from https://rustup.rs" }
Push-Location $root
try { & $cargo build --release --quiet; if ($LASTEXITCODE -ne 0) { throw "Crosshair build failed" } }
finally { Pop-Location }
New-Item -ItemType Directory -Force "$root\bin" | Out-Null
$built = "$root\target\release\CrosshairR.exe"; $dest = "$root\bin\CrosshairR.exe"
if (-not (Test-Path $dest) -or (Get-FileHash $built).Hash -ne (Get-FileHash $dest).Hash) {
    try { Copy-Item $built $dest -Force }
    catch { throw "Couldn't replace bin\CrosshairR.exe - exit Crosshair R from its tray icon first." }
}
"Built $dest ($([math]::Round((Get-Item $dest).Length / 1MB, 1)) MB)"
