param(
    [switch]$BuildApi
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot

function Get-GoVersion([string]$ModuleFile) {
    $match = Select-String -LiteralPath $ModuleFile -Pattern '^go\s+(\S+)' | Select-Object -First 1
    if (!$match) { throw "无法读取 Go 版本：$ModuleFile" }
    return $match.Matches[0].Groups[1].Value
}

function Invoke-GoModule([string]$Version, [string]$Directory, [string[]]$GoArgs) {
    $mount = (Resolve-Path -LiteralPath $Directory).Path
    & docker run --rm -v "${mount}:/src" -v zhisuan-go-mod-cache:/go/pkg/mod -w /src "golang:$Version-alpine" go @GoArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Go 命令失败：$Directory $($GoArgs -join ' ')"
    }
}

$desktopVersion = Get-GoVersion (Join-Path $project 'go.mod')
$apiVersion = Get-GoVersion (Join-Path $project 'backend\api\go.mod')

if (Get-Command node -ErrorAction SilentlyContinue) {
    $scripts = Get-ChildItem (Join-Path $project 'frontend\web') -Filter '*.js' | Sort-Object Name
    foreach ($file in $scripts) {
        & node --check $file.FullName
        if ($LASTEXITCODE -ne 0) { throw "JavaScript 语法检查失败：$($file.Name)" }
    }
} else {
    Write-Warning '未找到 node，跳过 JavaScript 语法检查。'
}

Invoke-GoModule $desktopVersion $project @('test', './...')
Invoke-GoModule $desktopVersion $project @('vet', './...')
Invoke-GoModule $apiVersion (Join-Path $project 'backend\api') @('test', './...')
Invoke-GoModule $apiVersion (Join-Path $project 'backend\api') @('vet', './...')

if ($BuildApi) {
    & docker compose -f (Join-Path $project 'docker-compose.yml') build api
    if ($LASTEXITCODE -ne 0) { throw 'API 镜像构建失败。' }
}

$layout = Join-Path $PSScriptRoot 'check-workspace-layout.ps1'
$reverse = Join-Path (Split-Path -Parent $project) 'reverse-engineering'
if ((Test-Path -LiteralPath $layout) -and (Test-Path -LiteralPath $reverse)) {
    & $layout
    if ($LASTEXITCODE -ne 0) { throw '工作区布局检查失败。' }
}

Write-Host '验证通过。'
