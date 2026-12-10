param(
    [Parameter(Mandatory)][string]$LightDirectory,
    [Parameter(Mandatory)][string]$BundledDirectory,
    [Parameter(Mandatory)][string]$ApiImage,
    [string]$DriverPackage = "$env:LOCALAPPDATA/ZhisuanLocal/PlaywrightRuntime/1.61.1/driver/package"
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$light = (Resolve-Path -LiteralPath $LightDirectory).Path
$bundled = (Resolve-Path -LiteralPath $BundledDirectory).Path
$driver = (Resolve-Path -LiteralPath $DriverPackage).Path
$origin = (& (Join-Path $light 'ZhisuanLocal.exe') --print-api-origin | Out-String).Trim()
if ($origin -notmatch '^http://127\.0\.0\.1:(\d+)$' -or $Matches[1] -eq '8788') {
    throw '验收包请编译到独立的本机测试端口，例如 http://127.0.0.1:38788。'
}
$port = ([uri]$origin).Port
if ((& (Join-Path $bundled 'ZhisuanLocal.exe') --print-api-origin | Out-String).Trim() -ne $origin) {
    throw '测试包的 API 地址不一致。'
}
$net = 'zhisuan-qa-' + [guid]::NewGuid().ToString('N')
$db = "$net-db"
$api = "$net-api"
$oldOrigin = $env:ZHISUAN_TEST_API_ORIGIN
$env:ZHISUAN_TEST_API_ORIGIN = $origin
$smoke = Join-Path $PSScriptRoot 'test-windows-candidate.cjs'
docker network create $net | Out-Null
try {
    docker run -d --name $db --network $net --network-alias db --health-cmd 'pg_isready -U test -d test' `
        --health-interval 1s --health-timeout 3s --health-retries 30 `
        -e POSTGRES_USER=test -e POSTGRES_PASSWORD=test -e POSTGRES_DB=test postgres:16-alpine | Out-Null
    for ($n = 0; $n -lt 30; $n++) {
        if ((docker inspect --format '{{.State.Health.Status}}' $db) -eq 'healthy') { break }
        Start-Sleep 1
    }
    docker run -d --name $api --network $net -p "127.0.0.1:${port}:8788" `
        -e DATABASE_URL=postgres://test:test@db:5432/test $ApiImage | Out-Null
    $ready = $false
    for ($n = 0; $n -lt 30; $n++) {
        try { $ready = (Invoke-WebRequest "$origin/health" -TimeoutSec 2).StatusCode -eq 200 } catch {}
        if ($ready) { break }
        Start-Sleep 1
    }
    if (!$ready) { throw '隔离测试 API 未就绪。' }
    node $smoke (Join-Path $light 'ZhisuanLocal.exe') $driver
    # Only the second synthetic user needs a local Chromium profile.
    @'
create function qa_seed() returns trigger language plpgsql as $$
declare g bigint;
begin
    insert into browser_groups(user_id,name) values(new.id,'QA') returning id into g;
    insert into browser_windows(user_id,group_id,name) values(new.id,g,'Local QA');
    insert into browser_windows(user_id,group_id,name,external_id) values(new.id,g,'Task QA','fixture-only');
    insert into json_store(username,store_key,value) values(new.username,'browser_api_config','{"host":"127.0.0.1","port":"1"}');
    return new;
end $$;
create trigger qa_seed after insert on users for each row execute function qa_seed();
'@ | docker exec -i $db psql -X -v ON_ERROR_STOP=1 -U test -d test
    node $smoke (Join-Path $bundled 'ZhisuanLocal.exe') $driver --bundled
    $stopped = docker exec $db psql -XAt -U test -d test -c "select count(*) from live_lottery_tasks t join browser_windows w on w.id=t.window_id and w.user_id=t.user_id where w.name='Task QA' and t.status='stopped'"
    if ($stopped -ne '1') { throw '停止任务后数据库中没有唯一的终态回执。' }
} finally {
    $env:ZHISUAN_TEST_API_ORIGIN = $oldOrigin
    foreach ($name in $api, $db) {
        if (docker ps -aq --filter "name=^/${name}$") { docker rm -fv $name | Out-Null }
    }
    docker network rm $net | Out-Null
}
