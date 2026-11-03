$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$install = Join-Path $env:RUNNER_TEMP 'Recon installation test'
$profile = Join-Path $env:RUNNER_TEMP 'Recon profile test'
$env:APPDATA = Join-Path $profile 'Roaming'
$env:LOCALAPPDATA = Join-Path $profile 'Local'
$env:RECON_PROJECTS_HOME = Join-Path $profile 'Projects'
New-Item -ItemType Directory -Path $env:APPDATA, $env:LOCALAPPDATA, $env:RECON_PROJECTS_HOME -Force | Out-Null
$sentinel = Join-Path $env:RECON_PROJECTS_HOME 'keep-project.txt'
Set-Content $sentinel 'Projects must survive uninstall'
$setup = Resolve-Path target/windows-dist/Recon-windows-x64-setup.exe
$arguments = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$install`" /LOG=`"$env:RUNNER_TEMP/recon-install.log`""
$installer = Start-Process $setup -ArgumentList $arguments -PassThru -Wait
if ($installer.ExitCode -ne 0) { throw "Installation failed: $($installer.ExitCode)" }
$exe = Join-Path $install 'recon.exe'
if (!(Test-Path $exe)) { throw 'The installed app is missing' }
$expected = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"' | Select-Object -First 1).Matches.Groups[1].Value
if ((Get-Item $exe).VersionInfo.ProductVersion -ne $expected) { throw 'Executable version does not match Cargo.toml' }
# A release app must use the GUI subsystem rather than opening a console window.
$bytes = [IO.File]::ReadAllBytes($exe)
$pe = [BitConverter]::ToInt32($bytes, 0x3c)
if ([BitConverter]::ToUInt16($bytes, $pe + 24 + 68) -ne 2) { throw 'The app is not a Windows GUI executable' }
$app = Start-Process $exe -PassThru
try {
    $deadline = (Get-Date).AddSeconds(30)
    do {
        Start-Sleep -Milliseconds 500
        $app.Refresh()
        if ($app.HasExited) { throw "The app exited during startup: $($app.ExitCode)" }
    } while ($app.MainWindowHandle -eq 0 -and (Get-Date) -lt $deadline)
    if ($app.MainWindowHandle -eq 0) { throw 'No application window appeared' }
    if ($app.MainWindowTitle -ne 'Recon') { throw "Unexpected window title: $($app.MainWindowTitle)" }
    if (!$app.CloseMainWindow()) { throw 'The native Close button could not close the app' }
    if (!$app.WaitForExit(15000)) { throw 'The app did not save and close' }
    if ($app.ExitCode -ne 0) { throw "The app exited with $($app.ExitCode)" }
    if (!(Test-Path "$env:APPDATA/recon/config.toml")) { throw 'Settings were not saved in the Windows profile' }
} finally {
    if (!$app.HasExited) { $app.Kill() }
}
$uninstall = Start-Process (Join-Path $install 'unins000.exe') -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru -Wait
if ($uninstall.ExitCode -ne 0) { throw 'Uninstall failed' }
if (Test-Path $exe) { throw 'Uninstall left the executable behind' }
if (!(Test-Path $sentinel)) { throw 'Uninstall removed project data' }
Write-Output 'Verified per-user install, GUI resources, native window startup, graceful close and uninstall without deleting projects.'
