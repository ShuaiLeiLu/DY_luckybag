param([string]$Image)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$compose = docker compose -f (Join-Path $project 'docker-compose.yml') config --format json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw '无法读取 API 构建配置。' }
$service = $compose.services.api
if (!$Image) { $Image = $service.image }
$dockerfile = Join-Path $service.build.context $service.build.dockerfile

docker build --network=none --pull=false --build-arg CARGO_NET_OFFLINE=true --platform linux/amd64 --file $dockerfile --tag $Image $service.build.context
if ($LASTEXITCODE -ne 0) {
    throw '离线构建失败。请确认本机已有 Linux x64 的 Rust 基础镜像和依赖构建缓存。'
}
