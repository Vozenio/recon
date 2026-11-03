$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$version = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"' | Select-Object -First 1).Matches.Groups[1].Value
$package = Join-Path (Get-Location) 'target/windows-package'
$dist = Join-Path (Get-Location) 'target/windows-dist'
New-Item -ItemType Directory -Path $package, $dist -Force | Out-Null
Get-ChildItem $package -File | Remove-Item
Copy-Item target/release/recon.exe $package
Copy-Item icon/Recon.ico $package
# Ship the redistributable runtime beside the executable, including the portable build.
$vswhere = "${env:ProgramFiles(x86)}/Microsoft Visual Studio/Installer/vswhere.exe"
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$crt = Get-ChildItem "$vs/VC/Redist/MSVC" -Directory | Sort-Object Name -Descending | ForEach-Object {
    Join-Path $_.FullName 'x64/Microsoft.VC143.CRT'
} | Where-Object { Test-Path $_ } | Select-Object -First 1
if (!$crt) { throw 'MSVC redistributable runtime was not found' }
Copy-Item "$crt/*.dll" $package
$readme = @"
Recon $version for Windows x64

Run recon.exe. Windows 10 or later and a Direct3D 11 capable graphics driver are required.
No administrator rights are needed. No Rust or Node.js installation is needed.
Settings are in %APPDATA%\recon; local state and default projects are in %LOCALAPPDATA%.
Uninstalling does not remove project data. Custom shell tools run in Windows PowerShell.
Proxy certificates are trusted only when you explicitly import them for your current user.

Downloads and help: https://recon.vozen.io
Issues: https://github.com/Vozenio/recon/issues
"@
Set-Content (Join-Path $package 'README.txt') $readme -Encoding utf8
$iscc = "${env:ProgramFiles(x86)}/Inno Setup 6/ISCC.exe"
if (!(Test-Path $iscc)) { throw 'Install Inno Setup 6 before packaging' }
& $iscc "/DAppVersion=$version" icon/windows.iss
if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed' }
Copy-Item "$dist/Recon-$version-windows-x64-setup.exe" "$dist/Recon-windows-x64-setup.exe"
$zip = "$dist/Recon-$version-windows-x64.zip"
Compress-Archive -Path "$package/*" -DestinationPath $zip -Force
Copy-Item $zip "$dist/Recon-windows-x64.zip"
Get-ChildItem $dist -File | Where-Object Extension -in '.exe', '.zip' | Sort-Object Name | ForEach-Object {
    "$( (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower() )  $($_.Name)"
} | Set-Content "$dist/SHA256SUMS-windows.txt" -Encoding ascii
