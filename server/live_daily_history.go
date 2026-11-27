package main

const liveDailyHistoryMigration = `
alter table live_lottery_attempts add column if not exists window_name text;
alter table live_lottery_attempts add column if not exists group_name text;
alter table live_lottery_attempts add column if not exists prize_kind text check (prize_kind in ('diamond','item','gift'));
alter table live_lottery_attempts add column if not exists prize_quantity bigint check (prize_quantity>=0);
alter table live_lottery_attempts add column if not exists gift_unit_diamond bigint check (gift_unit_diamond between 0 and 1000000000);
alter table live_lottery_attempts add column if not exists authorized_diamond_cost integer not null default 0 check (authorized_diamond_cost in (0,1));
alter table live_lottery_attempts add column if not exists confirmed_diamond_cost integer not null default 0 check (confirmed_diamond_cost between 0 and authorized_diamond_cost);

with recorded_awards as (
	select distinct on (a.user_id,a.window_id,a.task_type,a.activity_id)
		a.user_id,a.window_id,a.task_type,a.activity_id,
		h.legacy_details->>'window_name' as window_name,h.legacy_details->>'group_name' as group_name,
		case when h.legacy_details->>'prize_count' ~ '^[0-9]{1,10}$' then
			case when h.legacy_details->>'prize_kind' in ('diamond','item','gift') then h.legacy_details->>'prize_kind'
				when h.legacy_details->>'prize_name'='钻石' then 'diamond'
				when a.task_type='lottery' and h.quantity=1 and nullif(h.legacy_details->>'prize_name','') is not null then 'item'
				when a.task_type='redBag' and h.quantity>0 and nullif(h.legacy_details->>'prize_name','') is not null then 'gift'
			end end as prize_kind,h.quantity
	from live_lottery_attempts a
	join local_history h on h.user_id=a.user_id and h.kind='winning'
		and jsonb_typeof(h.legacy_details->'detail_key')='string'
		and h.legacy_details->>'source'=case a.task_type when 'redBag' then 'liveRedBag' else 'liveLottery' end
		and md5(h.legacy_details->>'detail_key')=md5(
			(case a.task_type when 'redBag' then 'live-red-bag:' else 'live-lottery:' end)||a.window_id||':'||a.activity_id)
		and h.legacy_details->>'detail_key'=
			(case a.task_type when 'redBag' then 'live-red-bag:' else 'live-lottery:' end)||a.window_id||':'||a.activity_id
	where a.status='won' and (a.prize_kind is null or a.window_name is null or a.group_name is null)
	order by a.user_id,a.window_id,a.task_type,a.activity_id,h.id
)
update live_lottery_attempts a set
	window_name=coalesce(a.window_name,r.window_name), group_name=coalesce(a.group_name,r.group_name),
	prize_kind=coalesce(a.prize_kind,r.prize_kind),
	prize_quantity=coalesce(a.prize_quantity,case when r.prize_kind is not null then r.quantity end)
from recorded_awards r
where (a.user_id,a.window_id,a.task_type,a.activity_id)=(r.user_id,r.window_id,r.task_type,r.activity_id)
	and ((a.window_name is null and r.window_name is not null) or (a.group_name is null and r.group_name is not null)
		or (a.prize_kind is null and r.prize_kind is not null));

update live_lottery_attempts a set window_name=coalesce(a.window_name,w.name),group_name=coalesce(a.group_name,g.name)
from browser_windows w join browser_groups g on g.user_id=w.user_id and g.id=w.group_id
where w.user_id=a.user_id and w.id=a.window_id and (a.window_name is null or a.group_name is null);

create index if not exists live_attempts_daily_joined on live_lottery_attempts(user_id,joined_at) where joined_at is not null;
create index if not exists live_attempts_daily_won on live_lottery_attempts(user_id,updated_at) where status='won' and joined_at is not null;

create or replace view local_daily_history as
with events as (
	select a.user_id,a.window_id,a.window_name,coalesce(a.group_name,'') as group_name,a.task_id,a.task_type,
		date_trunc('day',a.joined_at at time zone interval '+08:00') as day,false as won,
		null::text as prize_kind,null::bigint as prize_quantity,null::bigint as gift_unit_diamond,
		nullif(a.confirmed_diamond_cost,0) as spend_diamonds
	from live_lottery_attempts a where a.joined_at is not null
	union all
	select a.user_id,a.window_id,a.window_name,coalesce(a.group_name,''),a.task_id,a.task_type,
		date_trunc('day',a.updated_at at time zone interval '+08:00'),true,a.prize_kind,a.prize_quantity,a.gift_unit_diamond,null::integer
	from live_lottery_attempts a where a.status='won' and a.joined_at is not null
), rolls as (
	select -max(task_id) as id,user_id,window_id,window_name,group_name,day,count(*) filter (where won) as total_wins,
		count(*) filter (where task_type='lottery') as lottery_events,
		count(*) filter (where task_type='lottery' and not won) as lottery_joins,
		count(*) filter (where task_type='lottery' and won) as lottery_wins,
		sum(spend_diamonds) filter (where task_type='lottery') as lottery_spend,
		sum(prize_quantity) filter (where task_type='lottery' and prize_kind='diamond') as lottery_diamonds,
		count(*) filter (where task_type='redBag') as red_events,
		count(*) filter (where task_type='redBag' and not won) as red_joins,
		count(*) filter (where task_type='redBag' and won) as red_wins,
		sum(spend_diamonds) filter (where task_type='redBag') as red_spend,
		sum(case prize_kind when 'diamond' then prize_quantity::numeric
			when 'gift' then prize_quantity::numeric * gift_unit_diamond end)
			filter (where task_type='redBag') as red_diamonds,
		sum(prize_quantity) filter (where prize_kind='item') as physical
	from events group by user_id,window_id,window_name,group_name,day
)
select id,user_id,kind,occurred_at,group_name,item,quantity,legacy_details from local_history where kind='daily'
union all
select id,user_id,'daily'::text,day at time zone interval '+08:00',group_name,'直播活动日报'::text,total_wins,
	jsonb_strip_nulls(jsonb_build_object(
		'source','liveActivity','date',to_char(day,'YYYY-MM-DD'),
		'window_id',window_id,'window_name',window_name,'group_name',nullif(group_name,''),
		'lottery_participant_count',case when lottery_events>0 then lottery_joins end,
		'lottery_win_count',case when lottery_events>0 then lottery_wins end,
		'lottery_spend_diamond_count',lottery_spend,
		'lottery_win_diamond_count',lottery_diamonds,
		'red_bag_participant_count',case when red_events>0 then red_joins end,
		'red_bag_win_count',case when red_events>0 then red_wins end,
		'red_bag_spend_diamond_count',red_spend,
		'red_bag_win_diamond_count',red_diamonds,
		'physical_count',physical))
from rolls;
`
