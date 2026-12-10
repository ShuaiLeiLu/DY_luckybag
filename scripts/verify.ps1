param(
    [switch]$BuildApi,
    [switch]$Browser
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot

$network = 'zhisuan-verify-' + [guid]::NewGuid().ToString('N')
$database = "$network-pg"
docker network create $network | Out-Null
if ($LASTEXITCODE -ne 0) { throw '无法创建验证用 Docker 网络。' }
try {
    $pgArgs = @('run', '--detach', '--rm', '--name', $database, '--network', $network, '--network-alias', 'postgres',
        '-e', 'POSTGRES_USER=test', '-e', 'POSTGRES_PASSWORD=test', '-e', 'POSTGRES_DB=test', 'postgres:16-alpine')
    docker @pgArgs | Out-Null
    if ($LASTEXITCODE -ne 0) { throw '无法启动验证用 PostgreSQL。' }
    $ready = $false
    for ($i = 0; $i -lt 30; $i++) {
        docker exec $database pg_isready -h 127.0.0.1 -U test -d test | Out-Null
        if ($LASTEXITCODE -eq 0) { $ready = $true; break }
        Start-Sleep -Seconds 1
    }
    if (!$ready) { throw '验证用 PostgreSQL 未就绪。' }
    $rustArgs = @('run', '--rm', '--network', $network, '-v', "${project}:/src",
        '-v', 'zhisuan-rust-registry:/usr/local/cargo/registry', '-v', 'zhisuan-rust-test-target:/src/target',
        '-w', '/src', '-e', 'ZHISUAN_TEST_DATABASE_URL=postgres://test:test@postgres:5432/test',
        'rust:1-bookworm', 'bash', '-ec', '
            apt-get update -qq
            apt-get install -y --no-install-recommends libgtk-3-dev libwebkit2gtk-4.1-dev nodejs
            rustup component add rustfmt clippy
            rustup target add wasm32-unknown-unknown
            for script in frontend/web/*.js; do node --check "$script"; done
            rustc --edition=2024 --test frontend/rust-ui/src/lib.rs -o /tmp/workbench-ui-tests
            /tmp/workbench-ui-tests
            node --test backend/rust-desktop/tests/bridge.mjs frontend/rust-ui/tests/workbench.mjs
            cargo fmt --all --check
            cargo clippy --workspace --all-targets --locked -- -D warnings
            cargo test -p zhisuan-api --all-targets --locked -- --include-ignored
            cargo test -p zhisuan-desktop --all-targets --locked
        ')
    docker @rustArgs
    if ($LASTEXITCODE -ne 0) { throw 'Rust 验证失败。' }
} finally {
    docker rm -f $database 2>$null | Out-Null
    docker network rm $network | Out-Null
}

if ($Browser) {
    if (!(Get-Command cargo -ErrorAction SilentlyContinue) -or
        !$env:ZHISUAN_BROWSER_TEST_ROOT -or !$env:ZHISUAN_BROWSER_TEST_NODE) {
        throw '浏览器测试需要本机 Cargo，以及 ZHISUAN_BROWSER_TEST_ROOT 和 ZHISUAN_BROWSER_TEST_NODE。'
    }
    Push-Location $project
    try {
        & cargo test -p zhisuan-desktop --locked --lib -- --ignored
        if ($LASTEXITCODE -ne 0) { throw 'Rust 桌面 Chromium 集成测试失败。' }
    } finally {
        Pop-Location
    }
}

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
