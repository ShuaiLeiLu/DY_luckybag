param(
    [Parameter(Mandatory)][string]$PreviousImage,
    [Parameter(Mandatory)][string]$CandidateImage
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$net = 'zhisuan-upgrade-' + [guid]::NewGuid().ToString('N')
$db = "$net-db"
$api = "$net-api"

function Start-Api([string]$Image) {
    docker run -d --name $api --network $net -p '127.0.0.1::8788' `
        -e DATABASE_URL=postgres://test:test@db:5432/test $Image | Out-Null
    $origin = 'http://' + (docker port $api 8788/tcp).Trim()
    for ($attempt = 0; $attempt -lt 30; $attempt++) {
        try {
            if ((Invoke-WebRequest "$origin/health" -TimeoutSec 2).StatusCode -eq 200) { return $origin }
        } catch {}
        Start-Sleep 1
    }
    throw "测试镜像没有就绪：$Image"
}

function Invoke-Api([string]$Origin, [string]$Route, $Body, [string]$Token) {
    $headers = @{}
    if ($Token) { $headers.Authorization = "Bearer $Token" }
    $reply = Invoke-RestMethod "$Origin/api/$Route" -Method Post -Headers $headers `
        -ContentType 'application/json' -Body ($Body | ConvertTo-Json -Depth 12)
    if ($reply.code -ne 200) { throw "$Route 返回 $($reply.code)" }
    return $reply.data
}

function Test-RetainedRecords([string]$Origin, [string]$Token, [string]$Preference) {
    $prefs = Invoke-Api $Origin database/jsondb/get @{key='qa-upgrade'} $Token
    $group = Invoke-Api $Origin manager/getGroupList @{} $Token | Where-Object name -eq 'Upgrade group'
    $plan = Invoke-Api $Origin taskSchedules/list @{} $Token | Where-Object name -eq 'Upgrade plan'
    $history = Invoke-Api $Origin history/list @{kind='daily'; from='2026-12-02'; through='2026-12-02'} $Token
    if ($prefs.marker -ne $Preference -or $group.windows[0].name -ne 'Upgrade window' -or
        !$plan.id -or $plan.enabled -or $history.total -ne 1 -or $history.quantity -ne 3) {
        throw '升级或回退后偏好、窗口、计划或日报数据不一致。'
    }
}

docker network create $net | Out-Null
try {
    docker run -d --name $db --network $net --network-alias db --health-cmd 'pg_isready -U test -d test' `
        --health-interval 1s --health-timeout 3s --health-retries 30 `
        -e POSTGRES_USER=test -e POSTGRES_PASSWORD=test -e POSTGRES_DB=test postgres:16-alpine | Out-Null
    for ($attempt = 0; $attempt -lt 30; $attempt++) {
        if ((docker inspect --format '{{.State.Health.Status}}' $db) -eq 'healthy') { break }
        Start-Sleep 1
    }
    $account = @{ userName = 'upgrade01'; password = 'Test-qa-upgrade' }
    $origin = Start-Api $PreviousImage
    Invoke-Api $origin user/register $account | Out-Null
    $oldToken = (Invoke-Api $origin user/login $account).session
    if ((Invoke-Api $origin lottery/taskTemplateList @{} $oldToken).Count -ne 3) { throw '旧版初始模板不符。' }
    $template = Invoke-Api $origin lottery/taskTemplateSave @{name='before upgrade'; payload=@{preserve='legacy'}} $oldToken
    Invoke-Api $origin database/jsondb/set @{key='qa-upgrade'; value=@{marker='before'}} $oldToken | Out-Null
    # Seed an earned history record without external platform activity.
    @'
with owner as (select id from users where username='upgrade01'),
     grp as (insert into browser_groups(user_id,name) select id,'Upgrade group' from owner returning id,user_id)
insert into browser_windows(user_id,group_id,name) select user_id,id,'Upgrade window' from grp;
insert into local_task_schedules(user_id,name,group_ids,template_id,start_minute,end_minute,enabled)
select id,'Upgrade plan','{}',0,0,1,false from users where username='upgrade01';
insert into local_history(user_id,kind,fingerprint,occurred_at,group_name,item,quantity,legacy_details)
select id,'daily',sha256(convert_to('upgrade fixture','UTF8')),'2026-12-02T01:00:00Z','Upgrade group','daily',3,'{}'
from users where username='upgrade01';
'@ | docker exec -i $db psql -X -v ON_ERROR_STOP=1 -U test -d test
    Test-RetainedRecords $origin $oldToken before

    docker rm -f $api | Out-Null
    $origin = Start-Api $CandidateImage
    $items = Invoke-Api $origin lottery/taskTemplateList @{} $oldToken
    if ($items.Count -ne 4 -or ($items | Where-Object id -eq $template.id).payload.preserve -ne 'legacy') {
        throw '迁移后旧会话或模板读取失败。'
    }
    $newToken = (Invoke-Api $origin user/login $account).session
    Test-RetainedRecords $origin $newToken before
    Invoke-Api $origin database/jsondb/set @{key='qa-upgrade'; value=@{marker='after'}} $newToken | Out-Null
    $edited = Invoke-Api $origin lottery/taskTemplateSave @{
        id=$template.id; name='after upgrade'; revision=$template.revision; payload=@{preserve='roundtrip'}
    } $newToken

    docker rm -f $api | Out-Null
    $origin = Start-Api $PreviousImage
    Test-RetainedRecords $origin $newToken after
    $row = Invoke-Api $origin lottery/taskTemplateList @{} $newToken | Where-Object id -eq $template.id
    if ($row.reference -ne $template.reference -or $row.revision -ne $edited.revision -or $row.payload.preserve -ne 'roundtrip') {
        throw '旧版读取升级后写入的数据失败。'
    }
    Write-Output '升级和回退通过。旧账号、两版会话、模板修订、窗口、计划、偏好和历史记录均可读取。'
} finally {
    foreach ($name in $api, $db) {
        if (docker ps -aq --filter "name=^/${name}$") { docker rm -fv $name | Out-Null }
    }
    docker network rm $net | Out-Null
}
