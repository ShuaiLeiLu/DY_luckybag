param(
    [Parameter(Mandatory)][string]$ReleaseDirectory,
    [Parameter(Mandatory)][string]$PreviousDirectory,
    [string]$MakeNsis = 'makensis',
    [string]$CompilerImage
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$project = Split-Path -Parent $PSScriptRoot
$metadata = Get-Content (Join-Path $project 'desktop.json') -Raw | ConvertFrom-Json
$name = "$($metadata.name).exe"
$release = (Resolve-Path -LiteralPath $ReleaseDirectory).Path
$previous = (Resolve-Path -LiteralPath $PreviousDirectory).Path
$id = 'Zhisuan-Installer-QA-' + [guid]::NewGuid().ToString('N')
$fixture = (New-Item -ItemType Directory (Join-Path $project "build/.qa/$id")).FullName
$package = (New-Item -ItemType Directory (Join-Path $fixture 'package')).FullName
$installed = Join-Path $fixture 'custom-install'
$profile = Join-Path $fixture 'profile-fixture.txt'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) "$id.lnk"
$desktopShortcut = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) "$id.lnk"
$registryPath = "Software\Microsoft\Windows\CurrentVersion\Uninstall\$id"

function Read-RegisteredDirectory {
    foreach ($view in 'Registry32', 'Registry64') {
        $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser', $view)
        try {
            $key = $hive.OpenSubKey($registryPath)
            if ($key) {
                try { return $key.GetValue('InstallLocation') } finally { $key.Dispose() }
            }
        } finally { $hive.Dispose() }
    }
}

function Invoke-Setup([string]$File, [string]$Arguments) {
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -Wait -PassThru -WindowStyle Hidden
    if ($process.ExitCode -ne 0) { throw "安装器退出码 $($process.ExitCode)" }
}

function Assert-TestInstallPath {
    $resolved = (Resolve-Path -LiteralPath $installed).Path
    if ($resolved -ne [IO.Path]::Combine($fixture, 'custom-install') -or (Read-RegisteredDirectory) -ne $resolved) {
        throw '测试安装目录与本轮注册目录不一致。'
    }
    if (((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        (Get-ChildItem -LiteralPath $resolved -Force -Recurse -Attributes ReparsePoint)) {
        throw '测试安装目录包含重解析点。'
    }
}

if ((Read-RegisteredDirectory) -or (Test-Path -LiteralPath $shortcut) -or (Test-Path -LiteralPath $desktopShortcut)) {
    throw '测试标识已被使用。'
}
$oldManifest = Join-Path $previous '.mygo-files'
if (!(Test-Path -LiteralPath $oldManifest) -or (Get-Content $oldManifest) -notcontains 'zhisuan-service.exe') {
    throw '旧版样本须包含双进程版本的安装清单。'
}
Copy-Item -LiteralPath (Join-Path $project 'scripts/windows/installer.nsi'), (Join-Path $release $name) -Destination $package
$files = @($name)
$argsNsis = @('-V2', "-DAPP_EXE=$name", '-DAPP_SETUP=installer-fixture.exe', "-DAPP_NAME=$id",
    "-DAPP_VERSION=$($metadata.version)", "-DAPP_IDENTIFIER=$id", "-DAPP_INSTALL_DIR=$id", "-DAPP_DISPLAY_NAME=$id")
if (Test-Path -LiteralPath (Join-Path $release 'WebView2Loader.dll')) {
    $files += 'WebView2Loader.dll'
    Copy-Item -LiteralPath (Join-Path $release 'WebView2Loader.dll') -Destination $package
    $argsNsis += '-DAPP_LOADER'
}
[IO.File]::WriteAllText((Join-Path $package '.mygo-files'), ($files -join "`n") + "`n")
Push-Location -LiteralPath $package
try {
    if ($CompilerImage) {
        docker run --rm -v "${package}:/pkg" -w /pkg $CompilerImage makensis @argsNsis installer.nsi
    } else { & $MakeNsis @argsNsis installer.nsi }
} finally { Pop-Location }

$setup = Join-Path $package 'installer-fixture.exe'
function Uninstall-Fixture {
    Assert-TestInstallPath
    Invoke-Setup (Join-Path $installed 'Uninstall.exe') '/S'
    for ($i = 0; $i -lt 100 -and (Test-Path -LiteralPath $installed); $i++) { Start-Sleep -Milliseconds 100 }
}

try {
    Invoke-Setup $setup "/S /D=$installed"
    Assert-TestInstallPath
    if (!(Test-Path -LiteralPath $shortcut) -or (Test-Path -LiteralPath $desktopShortcut)) {
        throw '静默安装的快捷方式不符合预期。'
    }
    # Restore the two-process version's installed files. Keep the synthetic app's
    # registration so the next invocation must rediscover the custom directory.
    Copy-Item -LiteralPath (Join-Path $previous $name), (Join-Path $previous 'zhisuan-service.exe'), $oldManifest -Destination $installed -Force
    [IO.File]::WriteAllText($profile, 'profile retained')
    Invoke-Setup $setup '/S'
    Assert-TestInstallPath
    foreach ($file in $files + @('.mygo-files')) {
        if ((Get-FileHash (Join-Path $installed $file)).Hash -ne (Get-FileHash (Join-Path $package $file)).Hash) {
            throw "升级后的文件不一致 $file"
        }
    }
    if (Test-Path -LiteralPath (Join-Path $installed 'zhisuan-service.exe')) { throw '升级后发现旧后台程序。' }
    Uninstall-Fixture
    if ((Read-RegisteredDirectory) -or (Test-Path -LiteralPath $shortcut) -or (Test-Path -LiteralPath $installed) -or
        [IO.File]::ReadAllText($profile) -ne 'profile retained') { throw '卸载后的目录、注册或快捷方式不符合预期。' }
} finally {
    if ((Read-RegisteredDirectory) -eq $installed -and (Test-Path -LiteralPath (Join-Path $installed 'Uninstall.exe'))) {
        Uninstall-Fixture
    }
}
Write-Output 'Windows 静默安装、历史安装目录升级及卸载通过。'
