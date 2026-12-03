with active as materialized (
    select id from live_lottery_tasks
    where $2::bigint is null and $4::bigint is null and user_id=$1
      and status in ('waiting','prepared','joined')
), latest as materialized (
    (
        select id,batch_id from live_lottery_tasks
        where user_id=$1 and $2::bigint is null and $4::bigint is null
          and not exists(select 1 from active)
        -- Match the owner index so the planner can avoid a backward scan of the global primary key.
        order by id desc nulls last limit 1
    ) union all (
        select l.id,l.batch_id from live_lottery_tasks l
        where l.user_id=$1 and $2::bigint is not null and $4::bigint is null
          and l.schedule_run_id=(
              select r.id from local_task_schedule_runs r join local_task_schedules p on p.id=r.schedule_id
              where p.user_id=$1 and p.id=$2 and r.run_day=$3 and not r.superseded
              order by r.id desc limit 1
          )
        order by l.id desc limit 1
    )
), selection as (
    select id from active
    union all
    select id from latest where batch_id is null
    union all
    select l.id from latest join live_lottery_tasks l on l.user_id=$1 and l.batch_id=latest.batch_id
    union all
    select id from live_lottery_tasks where user_id=$1 and batch_id=$4
), selected as materialized (
    select l.id,l.window_id,l.template_id,l.status,l.activity_id,l.web_rid,l.end_time,l.joined_at,
           l.message,l.batch_id,l.task_type,l.rest_template,l.schedule_deadline,l.account_offline_stop_action,l.progress
    from selection join live_lottery_tasks l on l.id=selection.id
), stats as (
    select a.task_id,
        count(*) filter (where a.task_type='lottery' and a.joined_at is not null) as lottery_joined,
        count(*) filter (where a.task_type='lottery' and a.status='won') as lottery_wins,
        sum(a.prize_quantity) filter (where a.task_type='lottery' and a.status='won' and a.prize_kind='diamond') as lottery_earned,
        sum(a.confirmed_diamond_cost) filter (where a.task_type='lottery') as lottery_spent,
        count(*) filter (where a.task_type='redBag' and a.joined_at is not null) as red_joined,
        count(*) filter (where a.task_type='redBag' and a.status='won') as red_wins,
        sum(case a.prize_kind when 'diamond' then a.prize_quantity::numeric
            when 'gift' then a.prize_quantity::numeric*a.gift_unit_diamond end)
            filter (where a.task_type='redBag' and a.status='won') as red_earned,
        sum(a.confirmed_diamond_cost) filter (where a.task_type='redBag') as red_spent
    from live_lottery_attempts a
    where a.user_id=$1 and a.task_id=any(array(select id from selected)) group by a.task_id
)
select jsonb_strip_nulls(jsonb_build_object(
    'id',l.id,'windowId',l.window_id,'templateId',l.template_id,'status',l.status,
    'activityId',l.activity_id,'webRid',l.web_rid,'endTime',l.end_time,
    'joined',l.joined_at is not null,'message',nullif(l.message,''),'batchId',l.batch_id,
    'windowName',nullif(w.name,''),'taskType',l.task_type,
    'restTaskType',nullif(l.rest_template#>>'{config,taskType,value}',''),
    'scheduleDeadline',rtrim(rtrim(to_char(l.schedule_deadline at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US'),'0'),'.')||'Z',
    'offlineStopAction',nullif(l.account_offline_stop_action,''),
    'lotteryParticipationCount',coalesce(s.lottery_joined,0),'winningCount',coalesce(s.lottery_wins,0),
    'totalDiamonds',coalesce(s.lottery_earned,0),'spendDiamond',coalesce(s.lottery_spent,0),
    'redBagParticipationCount',coalesce(s.red_joined,0),'redBagWinningCount',coalesce(s.red_wins,0),
    'redBagTotalDiamonds',coalesce(s.red_earned,0),'redBagSpendDiamond',coalesce(s.red_spent,0)
)), l.progress
from selected l left join stats s on s.task_id=l.id
left join browser_windows w on w.user_id=$1 and w.id=l.window_id
order by l.id
