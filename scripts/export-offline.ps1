param(
    [string]$Destination,
    [string]$PlaywrightRuntimeArchive,
    [string]$ReleaseDirectory,
    [string]$ApiImage
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$release = if ($ReleaseDirectory) { (Resolve-Path -LiteralPath $ReleaseDirectory).Path } else { Join-Path $project 'build\windows-amd64' }
$metadata = Get-Content -LiteralPath (Join-Path $project 'desktop.json') -Raw | ConvertFrom-Json
if (!$Destination) { $Destination = Join-Path $project "build\offline-windows-amd64-$($metadata.version)" }
$Destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if (Test-Path -LiteralPath $Destination) { throw "目标目录已存在：$Destination" }

$executable = Join-Path $release "$($metadata.name).exe"
if ((& $executable --print-api-origin | Out-String).Trim() -ne 'http://127.0.0.1:8788' -or $LASTEXITCODE -ne 0) { throw '离线部署需要连接本机 API 的桌面程序。' }
$installer = Join-Path $release "$($metadata.slug)-setup-$($metadata.version)-amd64.exe"
foreach ($file in $executable, $installer) {
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw "请先构建 Windows 产物：$file" }
}
$requiredRuntimeEntries = @(
    'driver/node.exe',
    'driver/package/cli.js',
    'browsers/chromium-1228/chrome-win64/chrome.exe'
)
function Test-RuntimeArchive([string]$Path) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $bundle = [System.IO.Compression.ZipFile]::OpenRead($Path)
    try {
        $names = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
        foreach ($entry in $bundle.Entries) { [void]$names.Add($entry.FullName) }
        foreach ($required in $requiredRuntimeEntries) {
            if (!$names.Contains($required)) { throw "Playwright 运行时不完整：缺少 $required" }
        }
        $invalid = @($names | Where-Object {
            $_ -notmatch '^(driver|browsers)/' -or
            $_ -match '/chrome-win64/(bin|boot|dev|etc|go|home|lib|lib64|mnt|opt|proc|root|run|sbin|srv|sys|tmp|usr|var|w)/'
        })
        if ($invalid.Count -gt 0) {
            throw "Playwright 运行时含有非 Windows 条目，例如：$($invalid[0])"
        }
    } finally {
        $bundle.Dispose()
    }
}
if ($PlaywrightRuntimeArchive) {
    $PlaywrightRuntimeArchive = (Resolve-Path -LiteralPath $PlaywrightRuntimeArchive -ErrorAction Stop).Path
    Test-RuntimeArchive $PlaywrightRuntimeArchive
} else {
    $browserRuntime = Join-Path $env:LOCALAPPDATA 'ZhisuanLocal\PlaywrightRuntime\1.61.1'
    if (!(Test-Path -LiteralPath (Join-Path $browserRuntime 'driver\node.exe') -PathType Leaf) -or
        !(Test-Path -LiteralPath (Join-Path $browserRuntime 'browsers\chromium-1228\chrome-win64\chrome.exe') -PathType Leaf)) {
        throw "请先安装智算专用的 Playwright Chromium 运行时：$browserRuntime"
    }
    $chromeRoot = Join-Path $browserRuntime 'browsers\chromium-1228\chrome-win64'
    $linuxNames = @('bin','boot','dev','etc','go','home','lib','lib64','mnt','opt','proc','root','run','sbin','srv','sys','tmp','usr','var','w')
    $polluted = @(Get-ChildItem -LiteralPath $chromeRoot -Force -Directory -ErrorAction SilentlyContinue |
        Where-Object { $linuxNames -contains $_.Name })
    if ($polluted.Count -gt 0) {
        throw "Playwright 运行时目录含非 Windows 条目（$($polluted[0].Name)）。请用 -PlaywrightRuntimeArchive 指定已验证的运行时 ZIP。"
    }
}

Push-Location -LiteralPath $project
try {
    $configuration = docker compose config --format json | ConvertFrom-Json -AsHashtable
    if ($LASTEXITCODE -ne 0) { throw '无法读取 Docker Compose 配置。' }
    if ($configuration.services.api.image -ne "zhisuan-api:$($metadata.version)") {
        throw 'Compose 后端镜像版本与桌面版本不一致。'
    }
    if ($ApiImage) { $configuration.services.api.image = $ApiImage }
    $images = foreach ($name in 'api', 'postgres') {
        $service = $configuration.services[$name]
        $service.Remove('build')
        $service.pull_policy = 'never'
        $platform = docker image inspect $service.image --format '{{.Os}}/{{.Architecture}}'
        if ($LASTEXITCODE -ne 0 -or $platform -ne 'linux/amd64') { throw "找不到 Linux x64 镜像：$($service.image)" }
        $service.image
    }
    New-Item -ItemType Directory -Path $Destination | Out-Null
    $archive = Join-Path $Destination 'docker-images.tar'
    docker image save --platform linux/amd64 --output $archive @images
    if ($LASTEXITCODE -ne 0) { throw 'Docker 镜像导出失败，未生成可用离线包。' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $browserArchive = Join-Path $Destination 'playwright-runtime.zip'
    if ($PlaywrightRuntimeArchive) {
        Copy-Item -LiteralPath $PlaywrightRuntimeArchive -Destination $browserArchive
        Test-RuntimeArchive $browserArchive
    } else {
        $bundle = [System.IO.Compression.ZipFile]::Open($browserArchive, [System.IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($folder in 'driver', 'browsers') {
                $folderPath = Join-Path $browserRuntime $folder
                Get-ChildItem -LiteralPath $folderPath -Recurse -File | Where-Object {
                    !($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
                    !$_.FullName.StartsWith((Join-Path $browserRuntime 'browsers\.links\'), [StringComparison]::OrdinalIgnoreCase)
                } | ForEach-Object {
                    $entryName = $_.FullName.Substring($browserRuntime.Length + 1).Replace('\','/')
                    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                        $bundle, $_.FullName, $entryName, [System.IO.Compression.CompressionLevel]::Fastest
                    ) | Out-Null
                }
            }
        } finally {
            $bundle.Dispose()
        }
        Test-RuntimeArchive $browserArchive
    }
    Copy-Item -LiteralPath $executable, $installer -Destination $Destination
    $loader = Join-Path $release 'WebView2Loader.dll'
    if (Test-Path -LiteralPath $loader -PathType Leaf) { Copy-Item -LiteralPath $loader -Destination $Destination }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'start-offline.ps1') -Destination $Destination
    $configuration | ConvertTo-Json -Depth 30 | Set-Content -LiteralPath (Join-Path $Destination 'compose.json') -Encoding utf8
    @'
# 智算本地工作台 · Windows x64 离线部署

前提：Windows x64、已启用 Linux 容器的 Docker Desktop、已安装 Microsoft Edge WebView2 Runtime。

在本目录运行 `./start-offline.ps1`，会导入镜像、启动服务，并安装包内的 Playwright Chromium 运行时，再打开桌面。仅启动服务可传入 `-ServicesOnly`。

也可手动执行：

```powershell
docker load --input .\docker-images.tar
docker compose -f .\compose.json up -d --no-build --pull never --wait
```

首次使用浏览器功能前需运行 `./start-offline.ps1` 安装包内运行时。之后可双击 `ZhisuanLocal.exe`，或运行安装程序。运行时包括 Playwright 自带的 Node.js 和 Chromium。
数据库使用 Docker 命名卷。此包只含软件和镜像，不含原机器的用户及数据库内容。
停止服务并保留数据库：`docker compose -f .\compose.json stop`。
'@ | Set-Content -LiteralPath (Join-Path $Destination '部署说明.md') -Encoding utf8
    Get-ChildItem -LiteralPath $Destination -File | Get-FileHash -Algorithm SHA256 | ForEach-Object {
        '{0}  {1}' -f $_.Hash.ToLowerInvariant(), (Split-Path -Leaf $_.Path)
    } | Set-Content -LiteralPath (Join-Path $Destination 'SHA256SUMS.txt') -Encoding utf8
    Write-Output "离线包：$Destination"
} finally {
    Pop-Location
}
