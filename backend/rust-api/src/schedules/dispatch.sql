with tasks as materialized (
    select l.id,l.user_id,l.schedule_run_id,l.window_id,l.template_id,l.batch_id,l.status,l.task_type,
        l.rest_template#>>'{config,taskType,value}' as rest_task_type,
        r.schedule_id,r.deadline_at,plan.browser_group_ids,b.profile_id,b.external_id,b.seq,
        row_number() over (partition by r.id order by l.id) as position
    from live_lottery_tasks l join local_task_schedule_runs r on r.id=l.schedule_run_id
    join local_task_schedules plan on plan.id=r.schedule_id and plan.user_id=l.user_id
    join browser_windows b on b.id=l.window_id and b.user_id=l.user_id
    where l.user_id=$1 and r.state='running' and r.live_session_hash=$2 and r.live_seen_at>$3
      and r.deadline_at>$4 and l.status in ('waiting','prepared','joined')
), sources as (
    select first_task.id, jsonb_build_object(
        'collectionProfileIds',coalesce(array_agg(source.profile_id::text order by selected.position,source.id)
            filter (where source.id is not null),'{}'),
        'collectionExternalIds',coalesce(array_agg(coalesce(source.external_id,'') order by selected.position,source.id)
            filter (where source.id is not null),'{}')
    ) as collections
    from tasks first_task
    left join unnest(first_task.browser_group_ids) with ordinality as selected(id,position) on true
    left join browser_windows source on source.user_id=first_task.user_id and source.group_id=selected.id
    where first_task.position=1
    group by first_task.id
)
select jsonb_strip_nulls(jsonb_build_object(
    'id',t.id,'scheduleId',t.schedule_id,'scheduleRunId',t.schedule_run_id,'windowId',t.window_id,
    'templateId',t.template_id,'batchId',t.batch_id,'profileId',t.profile_id::text,
    'externalId',nullif(t.external_id,''),'seq',nullif(t.seq,0),'status',t.status,'taskType',t.task_type,
    'restTaskType',nullif(t.rest_task_type,''),
    'scheduleDeadline',rtrim(rtrim(to_char(t.deadline_at at time zone 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US'),'0'),'.')||'Z'
)) || coalesce(sources.collections,'{}'::jsonb)
from tasks t left join sources on sources.id=t.id
order by t.id
