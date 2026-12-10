param([switch]$ServicesOnly)

$ErrorActionPreference = 'Stop'
$compose = Join-Path $PSScriptRoot 'compose.json'
$images = Join-Path $PSScriptRoot 'docker-images.tar'
$desktop = Join-Path $PSScriptRoot 'ZhisuanLocal.exe'
$browserArchive = Join-Path $PSScriptRoot 'playwright-runtime.zip'

function Test-PlaywrightRuntime([string]$Directory) {
    return (Test-Path -LiteralPath (Join-Path $Directory 'driver\node.exe') -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $Directory 'driver\package\cli.js') -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $Directory 'browsers\chromium-1228\chrome-win64\chrome.exe') -PathType Leaf)
}

foreach ($file in $compose, $images, $desktop) {
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) {
        throw "离线包不完整：$file"
    }
}

$manifest = Join-Path $PSScriptRoot 'SHA256SUMS.txt'
if (!$ServicesOnly -and (Test-Path -LiteralPath $manifest -PathType Leaf)) {
    $desktopEntry = @(Get-Content -LiteralPath $manifest | Where-Object { $_ -match '^[0-9a-fA-F]{64}  ZhisuanLocal\.exe$' })
    if ($desktopEntry.Count) {
        if ($desktopEntry.Count -ne 1 -or !(Test-Path -LiteralPath $desktop -PathType Leaf) -or
            (Get-FileHash -LiteralPath $desktop -Algorithm SHA256).Hash -ne $desktopEntry[0].Substring(0,64)) {
            throw '离线包的桌面程序缺失或校验失败，请重新解压。'
        }
    }
}

if (!(Get-Command docker -ErrorAction SilentlyContinue)) {
    throw '未找到 Docker，请先安装并启动 Docker Desktop。'
}

$engine = docker info --format '{{.OSType}}/{{.Architecture}}' 2>$null
if ($LASTEXITCODE -ne 0 -or $engine -notin @('linux/x86_64', 'linux/amd64')) {
    throw '请先启动 Docker Desktop，并切换到 Linux x64 容器引擎。'
}

docker load --input $images
if ($LASTEXITCODE -ne 0) { throw '加载离线镜像失败。' }

docker compose -f $compose up -d --no-build --pull never --wait --wait-timeout 90
if ($LASTEXITCODE -ne 0) { throw '本地服务启动失败，未打开桌面。请查看 Docker Compose 日志。' }

if (!$ServicesOnly) {
    if (!(Test-Path -LiteralPath $browserArchive -PathType Leaf)) {
        throw "离线包缺少 Playwright 运行时：$browserArchive"
    }
    $runtimeRoot = Join-Path $env:LOCALAPPDATA 'ZhisuanLocal\PlaywrightRuntime'
    $runtime = Join-Path $runtimeRoot '1.61.1'
    if (!(Test-PlaywrightRuntime $runtime)) {
        $checksum = Get-Content -LiteralPath $manifest | Where-Object { $_ -match '^[0-9a-fA-F]{64}  playwright-runtime\.zip$' }
        if (@($checksum).Count -ne 1 -or (Get-FileHash -LiteralPath $browserArchive -Algorithm SHA256).Hash -ne $checksum.Substring(0,64)) {
            throw '离线包的 Playwright 运行时校验失败。'
        }
        New-Item -ItemType Directory -Path $runtimeRoot -Force | Out-Null
        $stage = Join-Path $runtimeRoot ('install-' + [guid]::NewGuid().ToString('N'))
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [System.IO.Compression.ZipFile]::ExtractToDirectory($browserArchive, $stage)
        if (!(Test-PlaywrightRuntime $stage)) {
            throw '离线包的 Playwright 运行时不完整。'
        }
        if (Test-Path -LiteralPath $runtime) {
            $backup = Join-Path $runtimeRoot ('previous-' + [guid]::NewGuid().ToString('N'))
            [System.IO.Directory]::Move($runtime, $backup)
        }
        [System.IO.Directory]::Move($stage, $runtime)
    }
    Start-Process -FilePath $desktop -WorkingDirectory $PSScriptRoot
}
