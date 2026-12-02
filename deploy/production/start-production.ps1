$ErrorActionPreference = 'Stop'

$runtime = Join-Path $env:LOCALAPPDATA 'ZhisuanLocal\PlaywrightRuntime\1.61.1'
$source = Join-Path $PSScriptRoot 'playwright'
$desktop = Join-Path $PSScriptRoot 'ZhisuanLocal.exe'
$runtimeFiles = @('driver\node.exe', 'driver\package\cli.js', 'browsers\chromium-1228\chrome-win64\chrome.exe')

if (!(Test-Path -LiteralPath $desktop -PathType Leaf)) {
    throw '请先解压完整的生产发布 ZIP，再运行此脚本。'
}
foreach ($file in $runtimeFiles) {
    if (!(Test-Path -LiteralPath (Join-Path $source $file) -PathType Leaf)) {
        throw "生产发布 ZIP 缺少 Playwright 运行时文件 $file。"
    }
}

if ($runtimeFiles | Where-Object { !(Test-Path -LiteralPath (Join-Path $runtime $_) -PathType Leaf) }) {
    New-Item -ItemType Directory -Path $runtime -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $source 'driver'), (Join-Path $source 'browsers') -Destination $runtime -Recurse -Force
}

Start-Process -FilePath $desktop -WorkingDirectory $PSScriptRoot
