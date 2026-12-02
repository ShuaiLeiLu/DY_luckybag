package main

import "context"

const schemaSQL = `create table if not exists users (id bigserial primary key, username text unique not null, password_hash text not null, salt text not null, created_at timestamptz not null default now());
create table if not exists local_sessions (token_hash bytea primary key, user_id bigint not null references users(id) on delete cascade, expires_at timestamptz not null);
create index if not exists local_sessions_expiry on local_sessions(expires_at);
alter table local_sessions add column if not exists desktop_profile_id text;
create unique index if not exists local_sessions_desktop_profile on local_sessions(user_id,desktop_profile_id) where desktop_profile_id is not null;
create table if not exists json_store (username text not null, store_key text not null, value jsonb not null, updated_at timestamptz not null default now(), primary key(username,store_key));
create table if not exists diagnostics (username text primary key, value jsonb not null default '{}'::jsonb, updated_at timestamptz not null default now());
create table if not exists task_templates (id bigserial primary key, username text not null, name text not null, payload jsonb not null default '{}'::jsonb, revision integer not null default 1, created_at timestamptz not null default now(), updated_at timestamptz not null default now());
alter table task_templates add column if not exists template_ref text not null default ('template_' || gen_random_uuid()::text);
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
    kind text not null,
    fingerprint bytea not null,
    occurred_at timestamptz not null,
    group_name text not null,
    item text not null,
    quantity bigint not null check (quantity >= 0),
    unique (user_id,kind,fingerprint)
);
alter table local_history add column if not exists legacy_details jsonb;
alter table local_history drop constraint if exists local_history_kind_check;
alter table local_history add constraint local_history_kind_check check (kind in ('daily','winning','gift','gift_batch'));
create index if not exists local_history_by_time on local_history(user_id,kind,occurred_at desc,id desc);
create index if not exists local_history_winning_key on local_history(user_id,md5(legacy_details->>'detail_key'))
    where kind='winning' and jsonb_typeof(legacy_details->'detail_key')='string';
create index if not exists local_history_gift_key on local_history(user_id,md5(legacy_details->>'record_key'))
    where kind='gift' and jsonb_typeof(legacy_details->'record_key')='string';
create index if not exists local_history_gift_batch_key on local_history(user_id,md5(legacy_details->>'batch_key'))
    where kind='gift_batch' and jsonb_typeof(legacy_details->'batch_key')='string';
create table if not exists daily_report_schedules (
    user_id bigint primary key references users(id) on delete cascade,
    enabled boolean not null,
    minute_of_day integer not null check (minute_of_day between 0 and 1439),
    range_days integer not null check (range_days between 1 and 31),
    group_name text not null,
    next_run_at timestamptz not null
);
create index if not exists daily_reports_due on daily_report_schedules(next_run_at) where enabled;
create table if not exists daily_report_runs (
    user_id bigint not null references users(id) on delete cascade,
    scheduled_at timestamptz not null,
    generated_at timestamptz not null default now(),
    report jsonb not null,
    primary key(user_id,scheduled_at)
);
create table if not exists local_feishu_daily_schedules (
    user_id bigint primary key references users(id) on delete cascade,
    next_run_at timestamptz,
    last_run_at timestamptz
);
create index if not exists local_feishu_daily_due on local_feishu_daily_schedules(next_run_at) where next_run_at is not null;
create table if not exists test_bag_tasks (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    template_id bigint not null,
    template_name text not null,
    config jsonb not null,
    status text not null check (status in ('running','completed','stopped')),
    started_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    next_at timestamptz,
    progress jsonb not null,
    check ((status = 'running') = (next_at is not null))
);
alter table test_bag_tasks add column if not exists rest_template jsonb;
alter table test_bag_tasks add column if not exists schedule_run_id bigint;
alter table test_bag_tasks add column if not exists schedule_group text;
alter table test_bag_tasks add column if not exists schedule_deadline timestamptz;
alter table test_bag_tasks add column if not exists active_rest_template jsonb;
create unique index if not exists test_bag_tasks_manual_running on test_bag_tasks(user_id) where status='running' and schedule_run_id is null;
drop index if exists test_bag_tasks_one_running;
create index if not exists test_bag_tasks_schedule_run on test_bag_tasks(schedule_run_id) where schedule_run_id is not null;
create index if not exists test_bag_tasks_due on test_bag_tasks(next_at,id) where status='running';
create index if not exists test_bag_tasks_user on test_bag_tasks(user_id,id desc);
create table if not exists local_task_schedules (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    name text not null,
    group_ids text[] not null,
    template_id bigint not null,
    start_minute smallint not null check (start_minute between 0 and 1439),
    end_minute smallint not null check (end_minute between 0 and 1439 and end_minute > start_minute),
    enabled boolean not null,
    revision integer not null default 1
);
create index if not exists local_task_schedules_user on local_task_schedules(user_id);
alter table local_task_schedules drop constraint if exists local_task_schedules_end_minute_check;
alter table local_task_schedules add constraint local_task_schedules_end_minute_check check (end_minute between 0 and 1439 and end_minute <> start_minute);
alter table local_task_schedules add column if not exists template_ref text not null default '';
alter table local_task_schedules add column if not exists legacy_id text;
alter table local_task_schedules add column if not exists browser_group_ids bigint[] not null default '{}';
alter table local_task_schedules add column if not exists execution text not null default 'live' check (execution in ('test','live'));
alter table local_task_schedules alter column execution set default 'live';
create unique index if not exists local_task_schedules_legacy on local_task_schedules(user_id,legacy_id) where legacy_id is not null;
create table if not exists local_task_schedule_runs (
    id bigint generated always as identity primary key,
    schedule_id bigint not null references local_task_schedules(id) on delete cascade,
    run_day date not null,
    deadline_at timestamptz not null,
    state text not null,
    message text not null
);
create index if not exists local_task_schedule_runs_day on local_task_schedule_runs(schedule_id,run_day,id desc);
alter table local_task_schedule_runs add column if not exists legacy_id text;
alter table local_task_schedule_runs add column if not exists legacy_created_at timestamptz;
alter table local_task_schedule_runs add column if not exists superseded boolean not null default false;
alter table local_task_schedule_runs add column if not exists live_dispatch_until timestamptz;
alter table local_task_schedule_runs add column if not exists live_session_hash bytea;
alter table local_task_schedule_runs add column if not exists live_seen_at timestamptz;
alter table local_task_schedule_runs add column if not exists live_started_at timestamptz;
alter table local_task_schedule_runs add column if not exists live_wait_for_worker_stop boolean not null default false;
alter table local_task_schedule_runs add column if not exists live_cleanup_until timestamptz;
alter table local_task_schedule_runs add column if not exists live_notify_plan jsonb;
create unique index if not exists local_task_schedule_runs_legacy on local_task_schedule_runs(schedule_id,legacy_id) where legacy_id is not null;
create unique index if not exists local_task_schedule_running on local_task_schedule_runs(schedule_id) where state='running';
create table if not exists local_schedule_feishu_notices (
	id bigint generated always as identity primary key,
	user_id bigint not null references users(id) on delete cascade,
	run_id bigint not null,
	phase text not null check (phase in ('start','end')),
	message text not null,
	statistics text not null default '',
	unique(run_id,phase)
);
alter table local_schedule_feishu_notices add column if not exists cleanup_session_hash bytea;
alter table local_schedule_feishu_notices add column if not exists cleanup_deadline timestamptz;
create table if not exists collected_bag_rooms (
    user_id bigint not null references users(id) on delete cascade,
    kind text not null check (kind in ('lottery','redBag')),
    activity_id text not null,
    web_rid text not null,
    end_time bigint not null check (end_time > 0),
    primary key(user_id,kind,activity_id)
);
create index if not exists collected_bag_rooms_lookup on collected_bag_rooms(user_id,kind,web_rid,end_time);
alter table collected_bag_rooms add column if not exists room_id text;
alter table collected_bag_rooms add column if not exists online_total bigint check (online_total >= 0);
alter table collected_bag_rooms add column if not exists lucky_count bigint check (lucky_count >= 0);
alter table collected_bag_rooms add column if not exists lottery_type double precision;
alter table collected_bag_rooms add column if not exists hit_rate double precision check (hit_rate >= 0);
alter table collected_bag_rooms add column if not exists lottery_metrics jsonb;
alter table collected_bag_rooms add column if not exists red_bag jsonb;
create table if not exists browser_groups (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    name text not null,
    unique(user_id,name),
    unique(user_id,id)
);
create table if not exists browser_windows (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    group_id bigint not null,
    name text not null,
    profile_id uuid not null unique default gen_random_uuid(),
    unique(user_id,group_id,name),
    foreign key(user_id,group_id) references browser_groups(user_id,id)
);
alter table browser_windows add column if not exists task_template_id bigint references task_templates(id) on delete set null;
alter table browser_windows add column if not exists wallet_diamonds numeric(20,2) not null default 0;
alter table browser_groups add column if not exists external_id text;
create unique index if not exists browser_groups_user_external on browser_groups(user_id,external_id) where external_id is not null and external_id <> '';
alter table browser_windows add column if not exists external_id text;
alter table browser_windows add column if not exists seq integer not null default 0;
create unique index if not exists browser_windows_user_external on browser_windows(user_id,external_id) where external_id is not null and external_id <> '';
create table if not exists live_lottery_tasks (
    id bigint generated always as identity primary key,
    user_id bigint not null references users(id) on delete cascade,
    window_id bigint not null,
    template_id bigint not null,
    status text not null check (status in ('waiting','prepared','joined','won','lost','unconfirmed','failed','stopped')),
    activity_id text,
    web_rid text,
    room_id text,
    end_time bigint,
    joined_at timestamptz,
    message text not null default '',
    updated_at timestamptz not null default now()
);
drop index if exists live_lottery_tasks_active;
create unique index if not exists live_lottery_tasks_active_window on live_lottery_tasks(user_id,window_id) where status in ('waiting','prepared','joined');
alter table live_lottery_tasks add column if not exists batch_id bigint;
create index if not exists live_lottery_tasks_batch on live_lottery_tasks(user_id,batch_id,id) where batch_id is not null;
alter table live_lottery_tasks add column if not exists config jsonb;
alter table live_lottery_tasks add column if not exists progress jsonb;
alter table live_lottery_tasks add column if not exists task_type text not null default 'lottery' check (task_type in ('lottery','redBag'));
alter table live_lottery_tasks add column if not exists schedule_run_id bigint references local_task_schedule_runs(id) on delete set null;
alter table live_lottery_tasks add column if not exists account_profile_observed_at bigint not null default 0;
alter table live_lottery_tasks add column if not exists account_offline_since bigint;
alter table live_lottery_tasks add column if not exists account_offline_stop_action text not null default '' check (account_offline_stop_action in ('','stop','stop-close'));
alter table live_lottery_tasks add column if not exists schedule_deadline timestamptz;
alter table live_lottery_tasks add column if not exists rest_template jsonb;
alter table live_lottery_tasks add column if not exists active_rest_template jsonb;
alter table live_lottery_tasks add column if not exists pending_template_sync jsonb;
alter table live_lottery_tasks add column if not exists match_assignment jsonb;
alter table live_lottery_tasks add column if not exists active_activity_kind text check (active_activity_kind in ('lottery','redBag'));
alter table live_lottery_tasks add column if not exists manual_session_hash bytea;
create index if not exists live_lottery_tasks_schedule_run on live_lottery_tasks(schedule_run_id) where schedule_run_id is not null;
alter table live_lottery_tasks drop constraint if exists live_lottery_tasks_user_id_window_id_activity_id_key;
drop index if exists live_lottery_tasks_activity;
alter table live_lottery_tasks drop constraint if exists live_lottery_tasks_status_check;
alter table live_lottery_tasks add constraint live_lottery_tasks_status_check
	check (status in ('waiting','prepared','joined','won','lost','unconfirmed','failed','stopped','completed'));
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
	primary key(user_id,window_id,task_type,activity_id)
);
do $$ begin
	if not exists (
		select 1 from pg_attribute where attrelid='live_lottery_attempts'::regclass and attname='task_type' and not attisdropped
	) then
		alter table live_lottery_attempts add column task_type text not null default 'lottery' check (task_type in ('lottery','redBag'));
		alter table live_lottery_attempts drop constraint live_lottery_attempts_pkey;
		alter table live_lottery_attempts add primary key(user_id,window_id,task_type,activity_id);
	end if;
end $$;
create index if not exists live_lottery_attempts_room on live_lottery_attempts(user_id,web_rid,end_time);
create index if not exists live_lottery_attempts_task on live_lottery_attempts(task_id);
alter table live_lottery_attempts add column if not exists preparation_hash bytea;
alter table live_lottery_attempts add column if not exists joined_receipt_hash bytea;
alter table live_lottery_attempts add column if not exists settled_receipt_hash bytea;
alter table live_lottery_attempts add column if not exists joined_platform_receipt_hash bytea;
alter table live_lottery_attempts add column if not exists settled_platform_receipt_hash bytea;
alter table live_lottery_attempts add column if not exists joined_receipt_source text not null default ''
	check (joined_receipt_source in ('','dom','platform'));
alter table live_lottery_attempts add column if not exists settled_receipt_source text not null default ''
	check (settled_receipt_source in ('','dom','platform'));
insert into live_lottery_attempts(task_id,user_id,window_id,task_type,activity_id,web_rid,room_id,end_time,status,joined_at,updated_at)
	select id,user_id,window_id,coalesce(active_activity_kind,task_type),activity_id,web_rid,room_id,end_time,status,joined_at,updated_at
	from live_lottery_tasks where activity_id is not null and web_rid is not null
	and status in ('prepared','joined','won','lost','unconfirmed','stopped')
	on conflict(user_id,window_id,task_type,activity_id) do nothing;
with earlier_temporary_attempts as (
	select l.id,count(*) as joined,count(*) filter (where a.status='won') as wins
	from live_lottery_tasks l join live_lottery_attempts a on a.task_id=l.id and a.task_type<>l.task_type
	where l.progress ? 'temporaryJoined' and not (l.progress ? 'otherKind') and a.joined_at is not null
	group by l.id
)
update live_lottery_tasks l set progress=jsonb_set(l.progress,'{otherKind}',jsonb_build_object('joined',a.joined,'wins',a.wins))
	from earlier_temporary_attempts a where l.id=a.id;
with prior_wins as (
	select a.user_id,a.task_id,a.window_id,a.activity_id,a.web_rid,a.room_id,a.updated_at,
		w.name as window_name,g.name as group_name,
		'live-lottery:'||a.window_id||':'||a.activity_id as detail_key
	from live_lottery_attempts a
	left join browser_windows w on w.id=a.window_id and w.user_id=a.user_id
	left join browser_groups g on g.id=w.group_id and g.user_id=a.user_id
	where a.task_type='lottery' and a.status='won' and a.joined_at is not null
)
insert into local_history(user_id,kind,fingerprint,occurred_at,group_name,item,quantity,legacy_details)
	select p.user_id,'winning',sha256(convert_to(p.detail_key,'UTF8')),p.updated_at,coalesce(p.group_name,''),'福袋中奖',0,
		jsonb_strip_nulls(jsonb_build_object(
			'source','liveLottery','task_type','lottery','task_id',p.task_id,'window_id',p.window_id,
			'detail_key',p.detail_key,'activity_id',p.activity_id,'web_rid',p.web_rid,'room_id',p.room_id,
			'window_name',p.window_name,'group_name',p.group_name,'win_time',trunc(extract(epoch from p.updated_at)*1000)::bigint
		))
	from prior_wins p where not exists (
		select 1 from local_history h where h.user_id=p.user_id and h.kind='winning'
		and jsonb_typeof(h.legacy_details->'detail_key')='string'
		and md5(h.legacy_details->>'detail_key')=md5(p.detail_key)
		and (h.legacy_details->>'detail_key') collate "C"=p.detail_key
	)
	on conflict(user_id,kind,fingerprint) do nothing;
` + liveDailyHistoryMigration

func (s *server) migrate(ctx context.Context) error {
	_, err := s.db.Exec(ctx, schemaSQL)
	if err != nil {
		return err
	}
	return s.backfillRedBagGiftPrices(ctx)
}
