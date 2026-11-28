param(
    [string]$Go = 'go',
    [string]$Image
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
if (!$Image) {
    $metadata = Get-Content -LiteralPath (Join-Path $project 'mygo.json') -Raw | ConvertFrom-Json
    $Image = "qihang-replica-api:$($metadata.version)"
}
$context = Join-Path ([IO.Path]::GetTempPath()) ('qihang-local-api-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $context | Out-Null
$variables = @('GOOS', 'GOARCH', 'CGO_ENABLED', 'GOPROXY')
$previous = @{}
foreach ($name in $variables) { $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
$certificateContainer = $null
try {
    $env:GOOS = 'linux'
    $env:GOARCH = 'amd64'
    $env:CGO_ENABLED = '0'
    $env:GOPROXY = 'off'
    Push-Location -LiteralPath (Join-Path $project 'backend\api')
    try {
        & $Go mod verify
        if ($LASTEXITCODE -ne 0) { throw 'Go 模块未缓存或校验失败；请先下载已锁定的模块。' }
        & $Go build -mod=readonly -trimpath '-ldflags=-s -w' -o (Join-Path $context 'qihang-api') .
        if ($LASTEXITCODE -ne 0) { throw '本地 Go 后端编译失败。' }
    } finally { Pop-Location }

    $compose = docker compose -f (Join-Path $project 'docker-compose.yml') config --format json | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw '无法读取离线包的 PostgreSQL 镜像。' }
    $certificateContainer = docker create --pull=never --platform linux/amd64 $compose.services.postgres.image
    if ($LASTEXITCODE -ne 0) { throw '离线构建需要缓存的 PostgreSQL 镜像以提供 TLS 根证书。' }
    docker cp "${certificateContainer}:/etc/ssl/certs/ca-certificates.crt" (Join-Path $context 'ca-certificates.crt')
    if ($LASTEXITCODE -ne 0) { throw '无法从缓存的 PostgreSQL 镜像读取 TLS 根证书。' }

    @'
FROM scratch
COPY qihang-api /qihang-api
COPY ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
USER 10001:10001
EXPOSE 8788
ENTRYPOINT ["/qihang-api"]
'@ | Set-Content -LiteralPath (Join-Path $context 'Dockerfile') -Encoding utf8
    docker build --network=none --pull=false --platform linux/amd64 --tag $Image $context
    if ($LASTEXITCODE -ne 0) { throw '本地 Docker 镜像打包失败。' }
} finally {
    if ($certificateContainer) { docker rm $certificateContainer | Out-Null }
    foreach ($name in $variables) { [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process') }
    foreach ($file in 'qihang-api', 'ca-certificates.crt', 'Dockerfile') {
        $path = Join-Path $context $file
        if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path }
    }
    if (!(Get-ChildItem -LiteralPath $context -Force | Select-Object -First 1)) { Remove-Item -LiteralPath $context }
}
