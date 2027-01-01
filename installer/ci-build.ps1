$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

function Get-VerifiedDownload($Url, $Path, $ExpectedHash) {
    Invoke-WebRequest -Uri $Url -OutFile $Path -UseBasicParsing
    if ((Get-FileHash -LiteralPath $Path).Hash -ne $ExpectedHash) {
        throw "SHA-256 mismatch for $Url"
    }
}

$root = Split-Path -Parent $PSScriptRoot
$tools = Join-Path $env:RUNNER_TEMP 'Lunareth-packaging'
New-Item -ItemType Directory -Path $tools -Force | Out-Null

$innoInstaller = Join-Path $tools 'innosetup.exe'
$innoUrl = 'https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x64.exe'
Get-VerifiedDownload $innoUrl $innoInstaller '8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0'
$inno = Join-Path $tools 'inno'
$process = Start-Process -FilePath $innoInstaller -ArgumentList @(
    '/VERYSILENT', '/NORESTART', '/CURRENTUSER', ('/DIR="{0}"' -f $inno)
) -Wait -PassThru -WindowStyle Hidden
if ($process.ExitCode -ne 0) { throw "Inno Setup installation failed: $($process.ExitCode)" }

& (Join-Path $PSScriptRoot 'build.ps1') -InnoCompiler (Join-Path $inno 'ISCC.exe')

$dist = Join-Path $root 'dist'
$setup = Join-Path $dist 'Lunareth-Setup.exe'
$maxSetupBytes = 13631488
$setupLength = (Get-Item -LiteralPath $setup).Length
if ($setupLength -gt $maxSetupBytes) {
    throw "Lunareth-Setup.exe exceeds 13 MiB limit ($setupLength > $maxSetupBytes bytes)"
}
$checksum = (Get-FileHash -LiteralPath $setup).Hash.ToLowerInvariant()

$arguments = '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART'
$install = Start-Process -FilePath $setup -ArgumentList ($arguments + '/TASKS=startup,desktopicon') -Wait -PassThru -WindowStyle Hidden
if ($install.ExitCode -ne 0) { throw "Lunareth installation failed: $($install.ExitCode)" }

$app = Join-Path $env:LOCALAPPDATA 'Programs\Lunareth'
$stage = Join-Path $dist 'Lunareth-Release'
foreach ($file in Get-ChildItem -LiteralPath $stage -Recurse -File) {
    $relative = $file.FullName.Substring($stage.Length + 1)
    if ((Get-FileHash -LiteralPath (Join-Path $app $relative)).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {
        throw "Installed file does not match: $relative"
    }
}

# Verify both shortcut targets and explicit icon files.
$expectedIcon = Join-Path $app 'lunareth-mint.ico'
$expectedStudio = Join-Path $app 'lunareth-studio.exe'
$startLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'Lunareth.lnk'
$desktopLink = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Lunareth.lnk'
$shortcutShell = New-Object -ComObject WScript.Shell
function Assert-LunarethShortcut($Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Missing Lunareth shortcut: $Path"
    }
    $link = $shortcutShell.CreateShortcut($Path)
    if ($link.TargetPath -ne $expectedStudio -or
        ($link.IconLocation -replace ',\s*0$', '').Trim() -ne $expectedIcon) {
        throw "Unexpected target or icon: $Path"
    }
}
Assert-LunarethShortcut $startLink
Assert-LunarethShortcut $desktopLink
if ((Get-FileHash -LiteralPath $expectedIcon).Hash -ne
    (Get-FileHash -LiteralPath (Join-Path $root 'assets\brand\lunareth_app.ico')).Hash) {
    throw 'Installed shortcut icon does not match approved artwork'
}
# Simulate a shortcut left over from the old EXE-icon-based installer.
$oldLink = $shortcutShell.CreateShortcut($desktopLink)
$oldLink.IconLocation = "$expectedStudio,0"
$oldLink.Save()

$expectedDaemon = Join-Path $app 'lunareth-daemon.exe'
$task = Get-ScheduledTask -TaskName 'Lunareth' -ErrorAction SilentlyContinue
if ($task) {
    if ($task.State -eq 'Disabled' -or $task.Actions.Execute -ne $expectedDaemon -or
        $task.Settings.DisallowStartIfOnBatteries -or $task.Settings.StopIfGoingOnBatteries -or
        $task.Settings.ExecutionTimeLimit -ne 'PT0S' -or $task.Triggers[0].CimClass.CimClassName -ne 'MSFT_TaskLogonTrigger') {
        throw 'Unexpected Lunareth startup task'
    }
    Write-Host 'Installed file hashes and startup scheduled task verified.'
} else {
    $runKeyPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    $runValue = (Get-ItemProperty -Path $runKeyPath -Name 'Lunareth' -ErrorAction SilentlyContinue).Lunareth
    if (-not $runValue -or $runValue.Trim('"') -ne $expectedDaemon) {
        throw 'Missing Lunareth startup scheduled task and HKCU Run fallback'
    }
    Write-Host 'Installed file hashes and HKCU Run startup fallback verified.'
}

# Reinstall over a fixture in an isolated config folder to verify that the
# installer keeps user files and creates a byte-identical pre-update snapshot.
$previousConfigDir = $env:LUNARETH_CONFIG_DIR
$env:LUNARETH_CONFIG_DIR = Join-Path $tools 'upgrade-fixture'
New-Item -ItemType Directory -Path $env:LUNARETH_CONFIG_DIR -Force | Out-Null
$fixture = Join-Path $env:LUNARETH_CONFIG_DIR 'config.json'
'{"volume":42,"library":[],"current":"","rotation_minutes":15}' | Set-Content -LiteralPath $fixture -Encoding ascii
$expectedConfigHash = (Get-FileHash -LiteralPath $fixture).Hash
try {
    $upgrade = Start-Process -FilePath $setup -ArgumentList ($arguments + '/TASKS=startup') -Wait -PassThru -WindowStyle Hidden
    if ($upgrade.ExitCode -ne 0 -or (Get-FileHash -LiteralPath $fixture).Hash -ne $expectedConfigHash) {
        throw 'Upgrade changed existing configuration'
    }
    $backups = @(Get-ChildItem -LiteralPath (Join-Path $env:LUNARETH_CONFIG_DIR 'update-backups') -Filter 'config-*.json')
    if ($backups.Count -eq 0 -or (Get-FileHash -LiteralPath $backups[0].FullName).Hash -ne $expectedConfigHash) {
        throw 'Upgrade did not create a matching configuration backup'
    }
    Assert-LunarethShortcut $startLink
    Assert-LunarethShortcut $desktopLink
    Write-Host 'Upgrade preserved settings, refreshed the existing desktop shortcut and made a verified backup.'
} finally {
    $env:LUNARETH_CONFIG_DIR = $previousConfigDir
}

$uninstaller = Join-Path $app 'unins000.exe'
$uninstall = Start-Process -FilePath $uninstaller -ArgumentList $arguments -Wait -PassThru -WindowStyle Hidden
$remainingTask = Get-ScheduledTask -TaskName 'Lunareth' -ErrorAction SilentlyContinue
$remainingRunValue = (Get-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Lunareth' -ErrorAction SilentlyContinue).Lunareth
if ($uninstall.ExitCode -ne 0 -or $remainingTask -or $remainingRunValue -or
    (Test-Path -LiteralPath $expectedDaemon) -or (Test-Path -LiteralPath $expectedIcon) -or
    (Test-Path -LiteralPath $startLink) -or (Test-Path -LiteralPath $desktopLink)) {
    throw 'Lunareth uninstall did not remove the app and startup entry'
}
Write-Host 'Uninstall removed the application and startup entry.'

if ((Get-FileHash -LiteralPath $setup).Hash.ToLowerInvariant() -ne $checksum) {
    throw 'Setup hash changed during verification'
}
"$checksum *Lunareth-Setup.exe" | Set-Content -LiteralPath (Join-Path $dist 'SHA256SUMS.txt') -Encoding ascii

# Publish separately inspectable components and the exact source revision.
$componentManifest = @(
    "Source commit: $env:GITHUB_SHA"
    "Build run: $env:GITHUB_RUN_ID"
    "Setup SHA-256: $checksum"
    foreach ($name in @('lunareth-daemon.exe', 'lunareth-studio.exe')) {
        $file = Join-Path $stage $name
        "$((Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()) *$name"
    }
)
$componentManifest | Set-Content -LiteralPath (Join-Path $dist 'BUILD-INFO.txt') -Encoding ascii
