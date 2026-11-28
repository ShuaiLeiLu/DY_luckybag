package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net/http"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"
)

type server struct {
	db *pgxpool.Pool
}
type response struct {
	Code    int    `json:"code"`
	Message string `json:"message,omitempty"`
	Data    any    `json:"data"`
}

func main() {
	if len(os.Args) == 2 && os.Args[1] == "healthcheck" {
		client := &http.Client{Timeout: 2 * time.Second}
		result, err := client.Get("http://127.0.0.1:" + getenv("PORT", "8788") + "/health")
		if err != nil {
			os.Exit(1)
		}
		result.Body.Close()
		if result.StatusCode != http.StatusOK {
			os.Exit(1)
		}
		return
	}
	ctx := context.Background()
	dsn := getenv("DATABASE_URL", "postgres://qihang:qihang@postgres:5432/qihang")
	var pool *pgxpool.Pool
	var err error
	for attempt := 1; attempt <= 30; attempt++ {
		pool, err = pgxpool.New(ctx, dsn)
		if err == nil {
			pingContext, cancel := context.WithTimeout(ctx, 2*time.Second)
			err = pool.Ping(pingContext)
			cancel()
			if err == nil {
				break
			}
			pool.Close()
			pool = nil
		}
		log.Printf("waiting for PostgreSQL (%d/30)", attempt)
		time.Sleep(2 * time.Second)
	}
	if err != nil || pool == nil {
		log.Fatal("postgres unavailable: ", err)
	}
	defer pool.Close()
	s := &server{db: pool}
	if err := s.migrate(ctx); err != nil {
		log.Fatal(err)
	}
	activatedAt := time.Now()
	if err := s.tickTaskSchedules(ctx, time.Time{}, activatedAt); err != nil {
		log.Fatal(err)
	}
	if err := s.activateFeishuDailyReports(ctx, activatedAt); err != nil {
		log.Fatal(err)
	}
	go s.runDailyScheduler(ctx)
	go s.runTaskSchedules(ctx, activatedAt)
	go s.runScheduleFeishuNotices(ctx)
	go s.runFeishuDailyReports(ctx)
	go s.runLocalBagTasks(ctx)
	mux := http.NewServeMux()
	mux.HandleFunc("/health", s.health)
	mux.HandleFunc("/api/", s.api)
	addr := ":" + getenv("PORT", "8788")
	log.Printf("qihang local Go API listening on %s", addr)
	httpServer := &http.Server{Addr: addr, Handler: withJSON(mux), ReadHeaderTimeout: 5 * time.Second, ReadTimeout: 15 * time.Second, WriteTimeout: 30 * time.Second, IdleTimeout: 60 * time.Second}
	log.Fatal(httpServer.ListenAndServe())
}

func (s *server) migrate(ctx context.Context) error {
	_, err := s.db.Exec(ctx, `create table if not exists users (id bigserial primary key, username text unique not null, password_hash text not null, salt text not null, created_at timestamptz not null default now());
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
alter table local_task_schedules add column if not exists template_ref text not null default '';
alter table local_task_schedules add column if not exists legacy_id text;
alter table local_task_schedules add column if not exists browser_group_ids bigint[] not null default '{}';
alter table local_task_schedules add column if not exists execution text not null default 'test' check (execution in ('test','live'));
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
`+liveDailyHistoryMigration)
	if err != nil {
		return err
	}
	return s.backfillRedBagGiftPrices(ctx)
}

func (s *server) health(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodGet {
		w.Header().Set("Allow", "GET")
		write(w, response{Code: 405})
		return
	}
	pingContext, cancel := context.WithTimeout(r.Context(), 2*time.Second)
	defer cancel()
	if err := s.db.Ping(pingContext); err != nil {
		write(w, response{Code: 503, Message: "本地数据库未就绪"})
		return
	}
	write(w, response{Code: 200, Data: map[string]any{"ok": true, "service": "qihang-local-go", "database": "postgresql"}})
}

func (s *server) api(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		w.Header().Set("Allow", "POST")
		write(w, response{Code: 405})
		return
	}
	if r.Header.Get("Origin") != "" || r.Header.Get("Sec-Fetch-Site") == "cross-site" {
		write(w, response{Code: 403, Message: "只接受本地客户端请求"})
		return
	}
	path := strings.TrimPrefix(r.URL.Path, "/api/")
	if path != "history/importSQLite" {
		r.Body = http.MaxBytesReader(w, r.Body, 1024*1024)
	}
	switch path {
	case "user/register":
		s.register(w, r)
		return
	case "user/login":
		s.login(w, r)
		return
	}
	identity, err := s.authenticate(r)
	if errors.Is(err, errSession) {
		write(w, response{Code: 401, Message: "请先登录本地账号"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	r = r.WithContext(context.WithValue(r.Context(), identityKey{}, identity))
	if path == "history/importSQLite" {
		s.importSQLite(w, r)
		return
	}
	if path == "templates/import" {
		s.importTemplates(w, r)
		return
	}
	if path != "user/logout" && path != "user/getUserInfo" {
		var values map[string]any
		if err := decode(r, &values); err != nil || values == nil {
			write(w, response{Code: 400, Message: "请求正文必须是 JSON 对象"})
			return
		}
		r = r.WithContext(context.WithValue(r.Context(), bodyKey{}, values))
	}
	switch path {
	case "user/logout":
		s.logout(w, r)
	case "user/getUserInfo":
		s.userInfo(w, r)
	case "diagnostics/get":
		s.diagnosticsGet(w, r)
	case "diagnostics/set":
		s.diagnosticsSet(w, r)
	case "database/jsondb/get":
		s.jsonGet(w, r)
	case "database/jsondb/set":
		s.jsonSet(w, r)
	case "database/jsondb/delete":
		s.jsonDelete(w, r)
	case "notifications/sounds/get":
		s.notificationSettingsGet(w, r, false)
	case "notifications/sounds/set":
		s.notificationSettingsSet(w, r, false)
	case "notifications/settings/get":
		s.notificationSettingsGet(w, r, true)
	case "notifications/settings/set":
		s.notificationSettingsSet(w, r, true)
	case "notifications/feishu/test":
		notificationFeishuTest(w, r)
	case "lottery/taskTemplateList":
		s.templateList(w, r)
	case "lottery/taskTemplateSave":
		s.templateSave(w, r)
	case "lottery/taskTemplateDelete":
		s.templateDelete(w, r)
	case "lottery/taskTemplateDuplicate":
		s.templateDuplicate(w, r)
	case "templates/previewBagPlan":
		previewBagPlan(w, r)
	case "templates/inspectBagRound":
		inspectBagRound(w, r)
	case "templates/archive":
		s.exportTemplates(w, r)
	case "history/import":
		s.importHistory(w, r)
	case "history/list":
		s.listHistory(w, r)
	case "reports/schedule/get":
		s.getDailySchedule(w, r)
	case "reports/schedule/save":
		s.saveDailySchedule(w, r)
	case "reports/runs":
		s.listDailyReports(w, r)
	case "manager/startTask":
		s.startTask(w, r)
	case "manager/assignRoom":
		s.assignTaskRoom(w, r)
	case "manager/stopTask":
		s.stopTask(w, r)
	case "manager/testTaskStatus":
		s.localBagTaskStatus(w, r)
	case "manager/liveLotteryStatus":
		s.liveLotteryTaskStatus(w, r)
	case "manager/liveLotteryRunStatus":
		s.liveLotteryRunStatus(w, r)
	case "manager/startLiveLotteryBatch":
		s.startLiveLotteryBatch(w, r)
	case "manager/stopLiveLotteryBatch":
		s.stopLiveLotteryBatch(w, r)
	case "manager/stopSelectedLiveLotteryTasks":
		s.stopSelectedLiveLotteryTasks(w, r)
	case "manager/stopLiveLotteryWindows":
		s.stopLiveLotteryWindows(w, r)
	case "manager/liveLotteryUpdate":
		s.updateLiveLotteryTask(w, r)
	case "manager/liveAccountObserved":
		s.recordLiveAccountObservation(w, r)
	case "manager/syncTestTaskTemplate":
		s.syncTestTaskTemplate(w, r)
	case "manager/syncLiveTemplate":
		s.syncLiveTemplate(w, r)
	case "manager/listTestTaskSyncTargets":
		s.listLocalBagSyncCandidates(w, r)
	case "manager/getGroupList":
		s.listBrowserGroups(w, r)
	case "manager/liveCollectionScope":
		s.liveCollectionScope(w, r)
	case "browser/saveGroup":
		s.saveBrowserGroup(w, r)
	case "browser/removeGroup":
		s.removeBrowserGroup(w, r)
	case "browser/saveAccount":
		s.saveBrowserWindow(w, r)
	case "browser/bindTaskTemplate":
		s.bindWindowTaskTemplate(w, r)
	case "browser/removeAccount":
		s.removeBrowserWindow(w, r)
	case "browser/openAccountBrowser":
		s.browserWindowProfile(w, r)
	case "v2/addLiveRoom":
		s.addCollectedBagRooms(w, r)
	case "v2/checkLiveRoom":
		s.checkCollectedBagRooms(w, r)
	case "v2/live-room/match":
		s.matchCollectedBagRooms(w, r)
	case "taskSchedules/list":
		s.listTaskSchedules(w, r)
	case "taskSchedules/liveDispatch":
		s.claimLiveScheduleTasks(w, r)
	case "taskSchedules/save":
		s.saveTaskSchedule(w, r)
	case "taskSchedules/setEnabled":
		s.setTaskScheduleEnabled(w, r)
	case "taskSchedules/remove":
		s.removeTaskSchedule(w, r)
	case "taskSchedules/importLegacy":
		s.importLegacyTaskSchedules(w, r)
	default:
		write(w, response{Code: 404, Message: "本地服务未实现接口: " + path})
	}
}

func decode(r *http.Request, dst any) error {
	decoder := json.NewDecoder(r.Body)
	decoder.UseNumber()
	if err := decoder.Decode(dst); err != nil {
		return err
	}
	if decoder.Decode(new(any)) != io.EOF {
		return errors.New("multiple or malformed JSON values")
	}
	return nil
}

type bodyKey struct{}

func body(r *http.Request) map[string]any { return r.Context().Value(bodyKey{}).(map[string]any) }
func who(r *http.Request) string          { return currentUser(r).UserName }

func (s *server) diagnosticsGet(w http.ResponseWriter, r *http.Request) {
	var data []byte
	err := s.db.QueryRow(r.Context(), "select value from diagnostics where username=$1", who(r)).Scan(&data)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 200, Data: map[string]any{}})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: json.RawMessage(data)})
}

func (s *server) diagnosticsSet(w http.ResponseWriter, r *http.Request) {
	value, ok := body(r)["value"].(map[string]any)
	if !ok {
		write(w, response{Code: 400, Message: "诊断设置必须是 JSON 对象"})
		return
	}
	_, err := s.db.Exec(r.Context(), "insert into diagnostics(username,value) values($1,$2) on conflict(username) do update set value=excluded.value,updated_at=now()", who(r), value)
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: value})
}

func storeKey(w http.ResponseWriter, r *http.Request) (string, bool) {
	key, ok := body(r)["key"].(string)
	if !ok || len(key) == 0 || len(key) > 256 || strings.ContainsRune(key, 0) {
		write(w, response{Code: 400, Message: "无效的存储键"})
		return "", false
	}
	return key, true
}

func (s *server) jsonGet(w http.ResponseWriter, r *http.Request) {
	key, ok := storeKey(w, r)
	if !ok {
		return
	}
	var data []byte
	err := s.db.QueryRow(r.Context(), "select value from json_store where username=$1 and store_key=$2", who(r), key).Scan(&data)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 200})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: json.RawMessage(data)})
}

func (s *server) jsonSet(w http.ResponseWriter, r *http.Request) {
	key, ok := storeKey(w, r)
	if !ok {
		return
	}
	value, supplied := body(r)["value"]
	if !supplied {
		write(w, response{Code: 400, Message: "缺少存储值"})
		return
	}
	data, err := json.Marshal(value)
	if err != nil {
		write(w, response{Code: 400, Message: "无效的存储值"})
		return
	}
	_, err = s.db.Exec(r.Context(), "insert into json_store(username,store_key,value) values($1,$2,$3) on conflict(username,store_key) do update set value=excluded.value,updated_at=now()", who(r), key, json.RawMessage(data))
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: json.RawMessage(data)})
}

func (s *server) jsonDelete(w http.ResponseWriter, r *http.Request) {
	key, ok := storeKey(w, r)
	if !ok {
		return
	}
	_, err := s.db.Exec(r.Context(), "delete from json_store where username=$1 and store_key=$2", who(r), key)
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200})
}

type taskTemplate struct {
	ID        int64           `json:"id"`
	Reference string          `json:"reference"`
	Aliases   []string        `json:"aliases,omitempty"`
	Name      string          `json:"name"`
	Payload   json.RawMessage `json:"payload"`
	Revision  int             `json:"revision"`
	CreatedAt time.Time       `json:"createdAt"`
	UpdatedAt time.Time       `json:"updatedAt"`
}

func scanTemplate(row pgx.Row, includeAliases bool) (taskTemplate, error) {
	var template taskTemplate
	columns := []any{&template.ID, &template.Name, &template.Payload, &template.Revision, &template.CreatedAt, &template.UpdatedAt, &template.Reference}
	if includeAliases {
		columns = append(columns, &template.Aliases)
	}
	err := row.Scan(columns...)
	if err == nil {
		template.Payload, err = normalizeLegacyTaskTemplate(template.Payload, template.Name == "原有配置")
	}
	return template, err
}

const templateColumns = "id,name,payload,revision,created_at,updated_at,template_ref"

const templateAliasesSQL = `array(select a.reference from task_template_aliases a
        where a.username=t.username and a.template_id=t.id order by a.reference)`

func (s *server) templateList(w http.ResponseWriter, r *http.Request) {
	if err := s.ensureBuiltinTaskTemplates(r.Context(), currentUser(r)); err != nil {
		serverError(w, err)
		return
	}
	rows, err := s.db.Query(r.Context(), "select "+templateColumns+","+templateAliasesSQL+" from task_templates t where username=$1 order by updated_at desc,id desc", who(r))
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	templates := make([]taskTemplate, 0)
	for rows.Next() {
		template, err := scanTemplate(rows, true)
		if err != nil {
			serverError(w, err)
			return
		}
		templates = append(templates, template)
	}
	if err := rows.Err(); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: templates})
}

func readID(value any) (int64, bool) {
	id, err := strconv.ParseInt(fmt.Sprint(value), 10, 64)
	return id, err == nil && id > 0
}

func (s *server) templateSave(w http.ResponseWriter, r *http.Request) {
	values := body(r)
	name, _ := values["name"].(string)
	name = strings.TrimSpace(name)
	if name == "" || len([]rune(name)) > 120 || strings.ContainsRune(name, 0) {
		write(w, response{Code: 400, Message: "请输入 1–120 字的模板名称"})
		return
	}
	payload := values["payload"]
	if payload == nil {
		payload = map[string]any{}
	}
	data, err := json.Marshal(payload)
	if err != nil {
		write(w, response{Code: 400, Message: "无效的模板内容"})
		return
	}
	ctx, username := r.Context(), who(r)
	var row pgx.Row
	var id int64
	var expectedRevision *int32
	if values["id"] == nil {
		row = s.db.QueryRow(ctx, "insert into task_templates(username,name,payload) values($1,$2,$3) returning "+templateColumns, username, name, json.RawMessage(data))
	} else {
		var ok bool
		id, ok = readID(values["id"])
		if !ok {
			write(w, response{Code: 400, Message: "无效的模板编号"})
			return
		}
		if value := values["revision"]; value != nil {
			parsed, err := strconv.ParseInt(fmt.Sprint(value), 10, 32)
			if err != nil || parsed < 1 {
				write(w, response{Code: 400, Message: "无效的模板版本"})
				return
			}
			revision := int32(parsed)
			expectedRevision = &revision
		}
		row = s.db.QueryRow(ctx, `update task_templates set name=$1,payload=$2,revision=revision+1,updated_at=now()
			where id=$3 and username=$4 and ($5::integer is null or revision=$5) returning `+templateColumns,
			name, json.RawMessage(data), id, username, expectedRevision)
	}
	template, err := scanTemplate(row, false)
	if errors.Is(err, pgx.ErrNoRows) {
		if expectedRevision != nil {
			var exists bool
			if err := s.db.QueryRow(ctx, "select exists(select 1 from task_templates where id=$1 and username=$2)", id, username).Scan(&exists); err != nil {
				serverError(w, err)
				return
			}
			if exists {
				write(w, response{Code: 409, Message: "模板已在其他窗口修改，请刷新后重试"})
				return
			}
		}
		write(w, response{Code: 404, Message: "模板不存在"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: template})
}

func (s *server) templateDelete(w http.ResponseWriter, r *http.Request) {
	id, ok := readID(body(r)["id"])
	if !ok {
		write(w, response{Code: 400, Message: "无效的模板编号"})
		return
	}
	ctx := r.Context()
	user := currentUser(r)
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	if err := lockTemplateOwner(ctx, tx, user.UserID); err != nil {
		serverError(w, err)
		return
	}
	var exists, hasOther bool
	if err := tx.QueryRow(ctx, `select
		exists(select 1 from task_templates where username=$1 and id=$2),
		exists(select 1 from task_templates where username=$1 and id<>$2)`,
		user.UserName, id).Scan(&exists, &hasOther); err != nil {
		serverError(w, err)
		return
	}
	if !exists {
		write(w, response{Code: 404, Message: "模板不存在"})
		return
	}
	if !hasOther {
		write(w, response{Code: 409, Message: "至少需要保留一个任务模板"})
		return
	}
	if _, err := tx.Exec(ctx, `update browser_windows set task_template_id=(
		select id from task_templates where username=$3 and id<>$2 order by updated_at desc,id desc limit 1
	) where user_id=$1 and task_template_id=$2`, user.UserID, id, user.UserName); err != nil {
		serverError(w, err)
		return
	}
	if _, err := tx.Exec(ctx, "delete from task_templates where id=$1 and username=$2", id, user.UserName); err != nil {
		serverError(w, err)
		return
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200})
}

func (s *server) templateDuplicate(w http.ResponseWriter, r *http.Request) {
	values := body(r)
	id, ok := readID(values["id"])
	if !ok {
		write(w, response{Code: 400, Message: "无效的模板编号"})
		return
	}
	var name *string
	if value := values["name"]; value != nil {
		requested, valid := value.(string)
		requested = strings.TrimSpace(requested)
		if !valid || requested == "" || !historyText(requested, 120) {
			write(w, response{Code: 400, Message: "请输入 1–120 字的模板名称"})
			return
		}
		name = &requested
	}
	ctx, username := r.Context(), who(r)
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	source, err := scanTemplate(tx.QueryRow(ctx, "select "+templateColumns+" from task_templates where id=$1 and username=$2 for share", id, username), false)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 404, Message: "模板不存在"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	copied, err := scanTemplate(tx.QueryRow(ctx, `insert into task_templates(username,name,payload)
		values($1,coalesce($2::text,left($3,117)||'-副本'),$4) returning `+templateColumns,
		username, name, source.Name, source.Payload), false)
	if err != nil {
		serverError(w, err)
		return
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: copied})
}

func withJSON(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		next.ServeHTTP(w, r)
	})
}
func write(w http.ResponseWriter, result response) {
	w.Header().Set("Cache-Control", "no-store")
	w.WriteHeader(result.Code)
	_ = json.NewEncoder(w).Encode(result)
}
func serverError(w http.ResponseWriter, err error) {
	log.Printf("local database operation failed (%T)", err)
	write(w, response{Code: 500, Message: "本地服务暂时不可用"})
}
func getenv(k, d string) string {
	if v := os.Getenv(k); v != "" {
		return v
	}
	return d
}
