create table if not exists users (id bigserial primary key, username text unique not null, password_hash text not null, salt text not null, created_at timestamptz not null default now());
create table if not exists local_sessions (
    token_hash bytea primary key,
    user_id bigint not null references users(id) on delete cascade,
    expires_at timestamptz not null,
    desktop_profile_id text
);
create index if not exists local_sessions_expiry on local_sessions(expires_at);
create unique index if not exists local_sessions_desktop_profile on local_sessions(user_id,desktop_profile_id) where desktop_profile_id is not null;
create table if not exists json_store (username text not null, store_key text not null, value jsonb not null, updated_at timestamptz not null default now(), primary key(username,store_key));
create table if not exists diagnostics (username text primary key, value jsonb not null default '{}'::jsonb, updated_at timestamptz not null default now());
create table if not exists task_templates (
    id bigserial primary key,
    username text not null,
    name text not null,
    payload jsonb not null default '{}'::jsonb,
    revision integer not null default 1,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    template_ref text not null default ('template_' || gen_random_uuid()::text)
);
create unique index if not exists task_templates_owner_ref on task_templates(username,template_ref);
create unique index if not exists task_templates_owner_id on task_templates(username,id);
create table if not exists task_template_aliases (
    username text not null,
    template_id bigint not null,
    reference text not null,
    primary key(username,reference),
    foreign key(username,template_id) references task_templates(username,id) on delete cascade
);
create index if not exists task_template_aliases_owner_id on task_template_aliases(username,template_id);
create table if not exists local_history (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    kind text not null check (kind in ('daily','winning','gift','gift_batch')),
    fingerprint bytea not null,
    occurred_at timestamptz not null,
    group_name text not null,
    item text not null,
    quantity bigint not null check (quantity >= 0),
    legacy_details jsonb,
    unique (user_id,kind,fingerprint)
);
create index if not exists local_history_by_time on local_history(user_id,kind,occurred_at desc,id desc);
create index if not exists local_history_winning_key on local_history(user_id,md5(legacy_details->>'detail_key'))
    where kind='winning' and jsonb_typeof(legacy_details->'detail_key')='string';
create index if not exists local_history_gift_key on local_history(user_id,md5(legacy_details->>'record_key'))
    where kind='gift' and jsonb_typeof(legacy_details->'record_key')='string';
create index if not exists local_history_gift_batch_key on local_history(user_id,md5(legacy_details->>'batch_key'))
    where kind='gift_batch' and jsonb_typeof(legacy_details->'batch_key')='string';
create table if not exists local_feishu_daily_schedules (
    user_id bigint primary key references users(id) on delete cascade,
    next_run_at timestamptz,
    last_run_at timestamptz
);
create index if not exists local_feishu_daily_due on local_feishu_daily_schedules(next_run_at) where next_run_at is not null;
create table if not exists local_task_schedules (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    name text not null,
    group_ids text[] not null,
    template_id bigint not null,
    start_minute smallint not null check (start_minute between 0 and 1439),
    end_minute smallint not null constraint local_task_schedules_end_minute_check
        check (end_minute between 0 and 1439 and end_minute <> start_minute),
    enabled boolean not null,
    revision integer not null default 1,
    template_ref text not null default '',
    legacy_id text,
    browser_group_ids bigint[] not null default '{}',
    execution text not null default 'live' check (execution in ('test','live'))
);
create index if not exists local_task_schedules_user on local_task_schedules(user_id);
create unique index if not exists local_task_schedules_legacy on local_task_schedules(user_id,legacy_id) where legacy_id is not null;
create table if not exists local_task_schedule_runs (
    id bigint generated always as identity primary key,
    schedule_id bigint not null references local_task_schedules(id) on delete cascade,
    run_day date not null,
    deadline_at timestamptz not null,
    state text not null,
    message text not null,
    legacy_id text,
    legacy_created_at timestamptz,
    superseded boolean not null default false,
    live_dispatch_until timestamptz,
    live_session_hash bytea,
    live_seen_at timestamptz,
    live_started_at timestamptz,
    live_wait_for_worker_stop boolean not null default false,
    live_cleanup_until timestamptz,
    live_notify_plan jsonb
);
create index if not exists local_task_schedule_runs_day on local_task_schedule_runs(schedule_id,run_day,id desc);
create unique index if not exists local_task_schedule_runs_legacy on local_task_schedule_runs(schedule_id,legacy_id) where legacy_id is not null;
create unique index if not exists local_task_schedule_running on local_task_schedule_runs(schedule_id) where state='running';
create table if not exists local_schedule_feishu_notices (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    run_id bigint not null,
    phase text not null check (phase in ('start','end')),
    message text not null,
    statistics text not null default '',
    cleanup_session_hash bytea,
    cleanup_deadline timestamptz,
    unique(run_id,phase)
);
create table if not exists collected_bag_rooms (
    user_id bigint not null references users(id) on delete cascade,
    kind text not null check (kind in ('lottery','redBag')),
    activity_id text not null,
    web_rid text not null,
    end_time bigint not null check (end_time > 0),
    room_id text,
    online_total bigint check (online_total >= 0),
    lucky_count bigint check (lucky_count >= 0),
    lottery_type double precision,
    hit_rate double precision check (hit_rate >= 0),
    lottery_metrics jsonb,
    red_bag jsonb,
    primary key(user_id,kind,activity_id)
);
create table if not exists browser_groups (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    name text not null,
    external_id text,
    unique(user_id,name),
    unique(user_id,id)
);
create table if not exists browser_windows (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    group_id bigint not null,
    name text not null,
    profile_id uuid not null unique default gen_random_uuid(),
    task_template_id bigint references task_templates(id) on delete set null,
    wallet_diamonds numeric(20,2) not null default 0,
    external_id text,
    seq integer not null default 0,
    unique(user_id,group_id,name),
    foreign key(user_id,group_id) references browser_groups(user_id,id)
);
create unique index if not exists browser_groups_user_external on browser_groups(user_id,external_id) where external_id is not null and external_id <> '';
create unique index if not exists browser_windows_user_external on browser_windows(user_id,external_id) where external_id is not null and external_id <> '';
create table if not exists live_lottery_tasks (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    window_id bigint not null,
    template_id bigint not null,
    status text not null check (status in ('waiting','prepared','joined','won','lost','unconfirmed','failed','stopped','completed')),
    activity_id text,
    web_rid text,
    room_id text,
    end_time bigint,
    joined_at timestamptz,
    message text not null default '',
    updated_at timestamptz not null default now(),
    batch_id bigint,
    config jsonb,
    progress jsonb,
    task_type text not null default 'lottery' check (task_type in ('lottery','redBag')),
    schedule_run_id bigint references local_task_schedule_runs(id) on delete set null,
    account_profile_observed_at bigint not null default 0,
    account_offline_since bigint,
    account_offline_stop_action text not null default '' check (account_offline_stop_action in ('','stop','stop-close')),
    schedule_deadline timestamptz,
    rest_template jsonb,
    active_rest_template jsonb,
    pending_template_sync jsonb,
    match_assignment jsonb,
    active_activity_kind text check (active_activity_kind in ('lottery','redBag')),
    manual_session_hash bytea
);
create unique index if not exists live_lottery_tasks_active_window on live_lottery_tasks(user_id,window_id) where status in ('waiting','prepared','joined');
create index if not exists live_lottery_tasks_batch on live_lottery_tasks(user_id,batch_id,id) where batch_id is not null;
create index if not exists live_lottery_tasks_schedule_run on live_lottery_tasks(schedule_run_id) where schedule_run_id is not null;
create table if not exists live_lottery_attempts (
    task_id bigint not null references live_lottery_tasks(id) on delete cascade,
    user_id bigint not null references users(id) on delete cascade,
    window_id bigint not null,
    activity_id text not null,
    task_type text not null default 'lottery' check (task_type in ('lottery','redBag')),
    web_rid text not null,
    room_id text,
    end_time bigint,
    status text not null check (status in ('prepared','joined','won','lost','unconfirmed','stopped')),
    joined_at timestamptz,
    updated_at timestamptz not null,
    preparation_hash bytea,
    joined_receipt_hash bytea,
    settled_receipt_hash bytea,
    joined_platform_receipt_hash bytea,
    settled_platform_receipt_hash bytea,
    joined_receipt_source text not null default ''
        check (joined_receipt_source in ('','dom','platform')),
    settled_receipt_source text not null default ''
        check (settled_receipt_source in ('','dom','platform')),
    window_name text,
    group_name text,
    prize_kind text check (prize_kind in ('diamond','item','gift')),
    prize_quantity bigint check (prize_quantity>=0),
    gift_unit_diamond bigint check (gift_unit_diamond between 0 and 1000000000),
    authorized_diamond_cost integer not null default 0 check (authorized_diamond_cost in (0,1)),
    confirmed_diamond_cost integer not null default 0 check (confirmed_diamond_cost between 0 and authorized_diamond_cost),
    primary key(user_id,window_id,task_type,activity_id)
);
create index if not exists live_lottery_attempts_room on live_lottery_attempts(user_id,web_rid,end_time);
create index if not exists live_lottery_attempts_task on live_lottery_attempts(task_id);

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
