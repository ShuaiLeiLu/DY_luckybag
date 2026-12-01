package main

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"slices"
	"time"

	"github.com/jackc/pgx/v5"
)

type liveLotteryRun struct {
	BatchID *int64            `json:"batchId,omitempty"`
	Tasks   []liveLotteryTask `json:"tasks"`
}

var errLiveLotteryRoomFull = errors.New("直播间已达到账号数上限")
var errLiveLotteryDuplicate = errors.New("此账号窗口已有该活动的执行记录")

func availableLiveLotteryRooms(ctx context.Context, db liveLotteryQueryer, owner, windowID, now, limit int64, rooms []collectedMatchRoom) ([]collectedMatchRoom, error) {
	rows, err := db.Query(ctx, `select web_rid,window_id,task_type,activity_id from live_lottery_attempts where user_id=$1 and end_time>$2`, owner, now)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	roomWindows := make(map[string]map[int64]bool)
	attempted := make(map[[2]string]bool)
	for rows.Next() {
		var webRID, kind, activityID string
		var window int64
		if err := rows.Scan(&webRID, &window, &kind, &activityID); err != nil {
			return nil, err
		}
		if window == windowID {
			attempted[[2]string{kind, activityID}] = true
			continue
		}
		if roomWindows[webRID] == nil {
			roomWindows[webRID] = make(map[int64]bool)
		}
		roomWindows[webRID][window] = true
	}
	if err := rows.Err(); err != nil {
		return nil, err
	}
	return slices.DeleteFunc(rooms, func(room collectedMatchRoom) bool {
		activityID := room.LotteryID
		if room.kind == "redBag" {
			activityID = room.RedBagID
		}
		return int64(len(roomWindows[room.WebRID])) >= limit || attempted[[2]string{room.kind, activityID}]
	}), nil
}

func reserveLiveLotteryRoom(ctx context.Context, tx pgx.Tx, owner, windowID, now, limit int64, webRID, activity, kind string) error {
	if _, err := tx.Exec(ctx, `select pg_advisory_xact_lock(hashtextextended('live-lottery-room:'||$1::bigint::text||':'||$2::text,0))`, owner, webRID); err != nil {
		return err
	}
	var usage int64
	var duplicate bool
	if err := tx.QueryRow(ctx, `select count(distinct window_id) filter (where window_id<>$4),
		coalesce(bool_or(window_id=$4 and activity_id=$5 and task_type=$6),false)
		from live_lottery_attempts where user_id=$1 and web_rid=$2 and end_time>$3`, owner, webRID, now, windowID, activity, kind).Scan(&usage, &duplicate); err != nil {
		return err
	}
	if duplicate {
		return errLiveLotteryDuplicate
	}
	if usage >= limit {
		return errLiveLotteryRoomFull
	}
	return nil
}

type liveLotteryStartError struct {
	code    int
	message string
}

func (err *liveLotteryStartError) Error() string { return err.message }

func writeLiveLotteryStartError(w http.ResponseWriter, r *http.Request, err error) {
	var rejection *liveLotteryStartError
	if errors.As(err, &rejection) {
		write(w, response{Code: rejection.code, Message: rejection.message})
	} else {
		serverError(w, err)
	}
}

func (s *server) createLiveLotteryRun(ctx context.Context, owner localUser, sessionHash []byte, accounts []liveTaskAccount, kind string, continuous, windowTemplates bool) ([]liveLotteryTask, error) {
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback(ctx)
	if _, err := tx.Exec(ctx, `select id from users where id=$1 for no key update`, owner.UserID); err != nil {
		return nil, err
	}
	var sessionUser int64
	err = tx.QueryRow(ctx, `select user_id from local_sessions
		where token_hash=$1 and user_id=$2 and expires_at>now() for key share`, sessionHash, owner.UserID).Scan(&sessionUser)
	if errors.Is(err, pgx.ErrNoRows) {
		return nil, &liveLotteryStartError{401, "本地登录会话已失效"}
	}
	if err != nil {
		return nil, err
	}
	var active bool
	if err := tx.QueryRow(ctx, `select exists(select 1 from live_lottery_tasks where user_id=$1 and status in ('waiting','prepared','joined'))`, owner.UserID).Scan(&active); err != nil {
		return nil, err
	}
	if active {
		return nil, &liveLotteryStartError{409, "已有直播活动任务，请先处理当前任务"}
	}
	now := time.Now().UTC()
	targets, err := readLiveRunTargets(ctx, tx, owner, accounts, kind, continuous, windowTemplates)
	if err != nil {
		return nil, err
	}
	tasks, err := insertLiveLotteryTargets(ctx, tx, owner, targets, continuous, now, nil, sessionHash)
	if err != nil {
		return nil, err
	}
	return tasks, tx.Commit(ctx)
}

func readLiveRunTargets(ctx context.Context, tx pgx.Tx, owner localUser, accounts []liveTaskAccount, kind string, continuous, windowTemplates bool) ([]liveLotteryTarget, error) {
	if len(accounts) == 0 {
		return nil, &liveLotteryStartError{400, "请选择有效的账号窗口和任务模板"}
	}
	if windowTemplates {
		return readLiveWindowTemplates(ctx, tx, owner, accounts)
	}
	templateID := accounts[0].TemplateID
	template, err := scanTemplate(tx.QueryRow(ctx, "select "+templateColumns+" from task_templates where id=$1 and username=$2", templateID, owner.UserName), false)
	if errors.Is(err, pgx.ErrNoRows) {
		return nil, &liveLotteryStartError{404, "任务模板不存在"}
	}
	if err != nil {
		return nil, err
	}
	if err := validateLiveBrowserTemplate(template, kind, continuous); err != nil {
		return nil, err
	}
	return liveTargetsForTemplate(template, liveTaskAccountWindows(accounts), kind), nil
}

func (s *server) liveCollectionScope(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	kind, _ := input["taskType"].(string)
	accounts, accountsOK := readLiveTaskAccounts(input["accounts"])
	if !accountsOK {
		windows, windowsOK := readBrowserWindowIDs(input["windowIds"])
		templateID, templateOK := readID(input["templateId"])
		if !windowsOK || kind != "bound" && (!templateOK || kind != "lottery" && kind != "redBag") {
			write(w, response{Code: 400, Message: "请选择有效的账号窗口和任务模板"})
			return
		}
		if kind == "bound" {
			accounts = liveTaskAccountsForTemplate(windows, 0)
		} else {
			accounts = liveTaskAccountsForTemplate(windows, templateID)
		}
	}
	if kind != "bound" && kind != "lottery" && kind != "redBag" {
		write(w, response{Code: 400, Message: "请选择有效的账号窗口和任务模板"})
		return
	}
	windows := liveTaskAccountWindows(accounts)
	ctx, owner := r.Context(), currentUser(r)
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	if kind != "bound" {
		var owned int
		if err := tx.QueryRow(ctx, `select count(*) from browser_windows where user_id=$1 and id=any($2::bigint[])`, owner.UserID, windows).Scan(&owned); err != nil {
			serverError(w, err)
			return
		}
		if owned != len(windows) {
			write(w, response{Code: 404, Message: "所选任务窗口已变更，请刷新账号分组。"})
			return
		}
	}
	targets, err := readLiveRunTargets(ctx, tx, owner, accounts, kind, true, kind == "bound")
	if err != nil {
		writeLiveLotteryStartError(w, r, err)
		return
	}
	kinds := make(map[string]bool)
	checked := make(map[int64]bool)
	for _, target := range targets {
		kinds[target.kind] = true
		if checked[target.template.ID] {
			continue
		}
		checked[target.template.ID] = true
		config, err := decodeLocalBagConfig(target.template.Payload)
		if err != nil {
			serverError(w, err)
			return
		}
		rest, err := loadLiveRestTemplate(ctx, tx, owner.UserName, config)
		if err != nil {
			serverError(w, err)
			return
		}
		if rest != nil {
			config, err := decodeLocalBagConfig(rest.Config)
			if err != nil {
				serverError(w, err)
				return
			}
			kinds[taskTypeValue(config)] = true
		}
	}
	scope := "all"
	if len(kinds) == 1 {
		for kind := range kinds {
			scope = kind
		}
	}
	write(w, response{Code: 200, Data: map[string]string{"scope": scope}})
}

type liveLotteryTarget struct {
	windowID int64
	template taskTemplate
	kind     string
}

func readLiveWindowTemplates(ctx context.Context, tx pgx.Tx, owner localUser, accounts []liveTaskAccount) ([]liveLotteryTarget, error) {
	targets := make([]liveLotteryTarget, 0, len(accounts))
	templates := make(map[int64]liveLotteryTarget)
	for _, account := range accounts {
		windowID := account.WindowID
		var binding *int64
		err := tx.QueryRow(ctx, `select task_template_id from browser_windows where user_id=$1 and id=$2 for key share`,
			owner.UserID, windowID).Scan(&binding)
		if errors.Is(err, pgx.ErrNoRows) {
			return nil, &liveLotteryStartError{404, "账号窗口不存在，整批任务未启动"}
		}
		if err != nil {
			return nil, err
		}
		key := account.TemplateID
		if key == 0 && binding != nil {
			key = *binding
		}
		target, known := templates[key]
		if !known {
			template, err := scanTemplate(tx.QueryRow(ctx, "select "+templateColumns+`
				from task_templates where username=$1 and ($2::bigint=0 or id=$2) order by updated_at desc,id desc limit 1`,
				owner.UserName, key), false)
			if errors.Is(err, pgx.ErrNoRows) {
				return nil, &liveLotteryStartError{404, "账号窗口的任务模板不存在"}
			}
			if err != nil {
				return nil, err
			}
			config, err := decodeLocalBagConfig(template.Payload)
			if err != nil {
				return nil, &liveLotteryStartError{400, "账号窗口的任务模板无效"}
			}
			kind := taskTypeValue(config)
			if err := validateLiveBrowserTemplate(template, kind, true); err != nil {
				return nil, err
			}
			target = liveLotteryTarget{template: template, kind: kind}
			templates[key] = target
		}
		target.windowID = windowID
		targets = append(targets, target)
	}
	return targets, nil
}

func validateLiveBrowserTemplate(template taskTemplate, kind string, continuous bool) error {
	config, err := decodeLocalBagConfig(template.Payload)
	criteria, ok := templateMatchCriteria(config, "")
	if err != nil || !ok || criteria.kind != kind {
		return &liveLotteryStartError{400, "请选择与直播任务类型对应的模板"}
	}
	if kind == "lottery" {
		if !continuous && (criteria.fansClubRequired == nil || *criteria.fansClubRequired) {
			return &liveLotteryStartError{400, "请选择首轮为免费福袋的模板"}
		}
	}
	return nil
}

func liveTargetsForTemplate(template taskTemplate, windows []int64, kind string) []liveLotteryTarget {
	targets := make([]liveLotteryTarget, 0, len(windows))
	for _, windowID := range windows {
		targets = append(targets, liveLotteryTarget{windowID: windowID, template: template, kind: kind})
	}
	return targets
}

func insertLiveLotteryTargets(ctx context.Context, tx pgx.Tx, owner localUser, targets []liveLotteryTarget, continuous bool, now time.Time, schedule *taskScheduleRun, sessionHash []byte) ([]liveLotteryTask, error) {
	type taskSnapshot struct {
		payload  json.RawMessage
		progress *liveLotteryProgress
		rest     *localBagRestTemplate
	}
	configs := make(map[int64]taskSnapshot)
	var scheduleID *int64
	var deadline *time.Time
	if schedule != nil {
		scheduleID, deadline = &schedule.ID, &schedule.Deadline
	}
	tasks := make([]liveLotteryTask, 0, len(targets))
	var batchID *int64
	for _, target := range targets {
		template, windowID, kind := target.template, target.windowID, target.kind
		snapshot, saved := configs[template.ID]
		if continuous && !saved {
			snapshot.payload = template.Payload
			snapshot.progress = &liveLotteryProgress{RoundStarted: now}
			config, err := decodeLocalBagConfig(snapshot.payload)
			if err != nil {
				return nil, err
			}
			if kind == "lottery" && resolveBagPlan(config).Scope == "all" {
				state := newBagRound()
				snapshot.progress.BagRound = &state
			}
			snapshot.rest, err = loadLiveRestTemplate(ctx, tx, owner.UserName, config)
			if err != nil {
				return nil, err
			}
			configs[template.ID] = snapshot
		}
		var name string
		err := tx.QueryRow(ctx, `select name from browser_windows where user_id=$1 and id=$2 for key share`, owner.UserID, windowID).Scan(&name)
		if errors.Is(err, pgx.ErrNoRows) {
			return nil, &liveLotteryStartError{404, "账号窗口不存在，整批任务未启动"}
		}
		if err != nil {
			return nil, err
		}
		task, err := scanLiveLotteryTask(tx.QueryRow(ctx, `insert into live_lottery_tasks(user_id,window_id,template_id,status,config,progress,batch_id,task_type,schedule_run_id,schedule_deadline,rest_template,manual_session_hash)
			values($1,$2,$3,'waiting',$4,$5,$6,$7,$8,$9,$10,$11) returning `+liveLotteryColumns,
			owner.UserID, windowID, template.ID, snapshot.payload, snapshot.progress, batchID, kind, scheduleID, deadline, snapshot.rest, sessionHash))
		if err != nil {
			return nil, err
		}
		if len(targets) > 1 && batchID == nil {
			batchID = &task.ID
			if _, err := tx.Exec(ctx, `update live_lottery_tasks set batch_id=$1 where id=$1`, *batchID); err != nil {
				return nil, err
			}
			task.BatchID = batchID
		}
		task.WindowName = name
		tasks = append(tasks, task)
	}
	return tasks, nil
}

func (s *server) startLiveLotteryBatch(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	windowTemplates := input["windowTemplates"] == true
	accounts, accountsOK := readLiveTaskAccounts(input["accounts"])
	if !accountsOK {
		windows, validWindows := readBrowserWindowIDs(input["windowIds"])
		templateID, templateOK := readID(input["templateId"])
		if !validWindows || (!windowTemplates && !templateOK) {
			write(w, response{Code: 400, Message: "请选择有效的账号窗口和任务模板，窗口编号不能重复"})
			return
		}
		if windowTemplates {
			accounts = liveTaskAccountsForTemplate(windows, 0)
		} else {
			accounts = liveTaskAccountsForTemplate(windows, templateID)
		}
	}
	if len(accounts) == 0 || (!windowTemplates && (accounts[0].TemplateID <= 0 || len(accounts) < 2)) {
		write(w, response{Code: 400, Message: "请选择有效的账号窗口和任务模板，窗口编号不能重复"})
		return
	}
	kind := "lottery"
	if input["taskType"] == "redBag" {
		kind = "redBag"
	} else if input["taskType"] != nil && input["taskType"] != "lottery" {
		write(w, response{Code: 400, Message: "直播任务类型无效"})
		return
	}
	tasks, err := s.createLiveLotteryRun(r.Context(), currentUser(r), tokenDigest(bearer(r)), accounts, kind, true, windowTemplates)
	if err != nil {
		writeLiveLotteryStartError(w, r, err)
		return
	}
	write(w, response{Code: 200, Data: liveLotteryRun{BatchID: tasks[0].BatchID, Tasks: tasks}})
}

type liveLotteryQueryer interface {
	Query(context.Context, string, ...any) (pgx.Rows, error)
}

func readLiveLotteryRun(ctx context.Context, db liveLotteryQueryer, owner, id int64, batchID *int64) (liveLotteryRun, error) {
	run := liveLotteryRun{BatchID: batchID, Tasks: []liveLotteryTask{}}
	rows, err := db.Query(ctx, `select `+liveLotteryColumns+`,
		coalesce((select w.name from browser_windows w where w.user_id=$1 and w.id=live_lottery_tasks.window_id),'')
		from live_lottery_tasks where user_id=$1
		and (($3::bigint is null and id=$2) or batch_id=$3)
		order by id`, owner, id, batchID)
	if err != nil {
		return run, err
	}
	return readLiveLotteryRunTasks(ctx, db, owner, run, rows)
}

func readLiveLotteryActiveRun(ctx context.Context, db liveLotteryQueryer, owner int64) (liveLotteryRun, error) {
	run := liveLotteryRun{Tasks: []liveLotteryTask{}}
	rows, err := db.Query(ctx, `select `+liveLotteryColumns+`,
		coalesce((select w.name from browser_windows w where w.user_id=$1 and w.id=live_lottery_tasks.window_id),'')
		from live_lottery_tasks where user_id=$1
		and status in ('waiting','prepared','joined')
		order by id`, owner)
	if err != nil {
		return run, err
	}
	run, err = readLiveLotteryRunTasks(ctx, db, owner, run, rows)
	if err != nil {
		return run, err
	}
	run.BatchID = sharedLiveLotteryBatchID(run.Tasks)
	return run, nil
}

func readLiveLotteryRunTasks(ctx context.Context, db liveLotteryQueryer, owner int64, run liveLotteryRun, rows pgx.Rows) (liveLotteryRun, error) {
	defer rows.Close()
	for rows.Next() {
		var name string
		task, err := scanLiveLotteryTask(rows, &name)
		if err != nil {
			return run, err
		}
		task.WindowName = name
		run.Tasks = append(run.Tasks, task)
	}
	if err := rows.Err(); err != nil {
		return run, err
	}
	rows.Close()
	stats, err := readLiveLotteryTaskStats(ctx, db, owner, run.Tasks)
	if err != nil {
		return run, err
	}
	for index := range run.Tasks {
		if value, ok := stats[run.Tasks[index].ID]; ok {
			run.Tasks[index].LotteryParticipationCount = value.lotteryParticipationCount
			run.Tasks[index].WinningCount = value.winningCount
			run.Tasks[index].TotalDiamonds = value.totalDiamonds
			run.Tasks[index].SpendDiamond = value.spendDiamond
			run.Tasks[index].RedBagParticipationCount = value.redBagParticipationCount
			run.Tasks[index].RedBagWinningCount = value.redBagWinningCount
			run.Tasks[index].RedBagTotalDiamonds = value.redBagTotalDiamonds
			run.Tasks[index].RedBagSpendDiamond = value.redBagSpendDiamond
		}
	}
	return run, nil
}

func sharedLiveLotteryBatchID(tasks []liveLotteryTask) *int64 {
	if len(tasks) == 0 || tasks[0].BatchID == nil {
		return nil
	}
	batchID := *tasks[0].BatchID
	for _, task := range tasks[1:] {
		if task.BatchID == nil || *task.BatchID != batchID {
			return nil
		}
	}
	return &batchID
}

type liveLotteryTaskStats struct {
	lotteryParticipationCount int64
	winningCount              int64
	totalDiamonds             int64
	spendDiamond              int64
	redBagParticipationCount  int64
	redBagWinningCount        int64
	redBagTotalDiamonds       int64
	redBagSpendDiamond        int64
}

func readLiveLotteryTaskStats(ctx context.Context, db liveLotteryQueryer, owner int64, tasks []liveLotteryTask) (map[int64]liveLotteryTaskStats, error) {
	stats := make(map[int64]liveLotteryTaskStats, len(tasks))
	if len(tasks) == 0 {
		return stats, nil
	}
	ids := make([]int64, 0, len(tasks))
	for _, task := range tasks {
		ids = append(ids, task.ID)
	}
	rows, err := db.Query(ctx, `select task_id,
		count(*) filter (where task_type='lottery' and joined_at is not null),
		count(*) filter (where task_type='lottery' and status='won'),
		coalesce(sum(prize_quantity) filter (where task_type='lottery' and status='won' and prize_kind='diamond'),0),
		coalesce(sum(confirmed_diamond_cost) filter (where task_type='lottery'),0),
		count(*) filter (where task_type='redBag' and joined_at is not null),
		count(*) filter (where task_type='redBag' and status='won'),
		coalesce(sum(case prize_kind
			when 'diamond' then prize_quantity
			when 'gift' then prize_quantity*gift_unit_diamond
		end) filter (where task_type='redBag' and status='won'),0),
		coalesce(sum(confirmed_diamond_cost) filter (where task_type='redBag'),0)
		from live_lottery_attempts where user_id=$1 and task_id=any($2)
		group by task_id`, owner, ids)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	for rows.Next() {
		var id int64
		var value liveLotteryTaskStats
		if err := rows.Scan(&id, &value.lotteryParticipationCount, &value.winningCount, &value.totalDiamonds, &value.spendDiamond,
			&value.redBagParticipationCount, &value.redBagWinningCount, &value.redBagTotalDiamonds, &value.redBagSpendDiamond); err != nil {
			return nil, err
		}
		stats[id] = value
	}
	return stats, rows.Err()
}

func (s *server) liveLotteryRunStatus(w http.ResponseWriter, r *http.Request) {
	ctx := r.Context()
	owner := currentUser(r).UserID
	input := body(r)
	if input["scheduleId"] != nil {
		scheduleID, valid := readID(input["scheduleId"])
		if !valid {
			write(w, response{Code: 400, Message: "无效的计划编号"})
			return
		}
		var id int64
		var batchID *int64
		err := s.db.QueryRow(ctx, `select l.id,l.batch_id from live_lottery_tasks l
			where l.user_id=$1 and l.schedule_run_id=(
				select r.id from local_task_schedule_runs r join local_task_schedules s on s.id=r.schedule_id
				where s.user_id=$1 and s.id=$2 and r.run_day=$3::date and not r.superseded
				order by r.id desc limit 1
			) order by l.id desc limit 1`, owner, scheduleID, taskScheduleDay(time.Now())).Scan(&id, &batchID)
		if errors.Is(err, pgx.ErrNoRows) {
			write(w, response{Code: 200})
			return
		}
		if err != nil {
			serverError(w, err)
			return
		}
		run, err := readLiveLotteryRun(ctx, s.db, owner, id, batchID)
		if err != nil {
			serverError(w, err)
			return
		}
		write(w, response{Code: 200, Data: run})
		return
	}

	run, err := readLiveLotteryActiveRun(ctx, s.db, owner)
	if err != nil {
		serverError(w, err)
		return
	}
	if len(run.Tasks) != 0 {
		write(w, response{Code: 200, Data: run})
		return
	}

	var id int64
	var batchID *int64
	err = s.db.QueryRow(ctx, `select id,batch_id from live_lottery_tasks where user_id=$1
		order by id desc limit 1`, owner).Scan(&id, &batchID)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 200})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	run, err = readLiveLotteryRun(ctx, s.db, owner, id, batchID)
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: run})
}

func (s *server) stopLiveLotteryBatch(w http.ResponseWriter, r *http.Request) {
	s.stopLiveLotteryRun(w, r, nil)
}

func (s *server) stopSelectedLiveLotteryTasks(w http.ResponseWriter, r *http.Request) {
	windows, valid := readBrowserWindowIDs(body(r)["windowIds"])
	if !valid {
		write(w, response{Code: 400, Message: "请选择有效的账号窗口"})
		return
	}
	s.stopLiveLotteryRun(w, r, windows)
}

func (s *server) stopLiveLotteryWindows(w http.ResponseWriter, r *http.Request) {
	windows, ok := readBrowserWindowIDs(body(r)["windowIds"])
	if !ok {
		write(w, response{Code: 400, Message: "请先勾选要移除的窗口"})
		return
	}
	ctx := r.Context()
	owner := currentUser(r).UserID
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	// Serialize with new manual and scheduled tasks for these windows.
	if _, err := tx.Exec(ctx, `select id from users where id=$1 for no key update`, owner); err != nil {
		serverError(w, err)
		return
	}
	var owned int
	if err := tx.QueryRow(ctx, `with selected as (
		select id from browser_windows where user_id=$1 and id=any($2) for key share
	) select count(*) from selected`, owner, windows).Scan(&owned); err != nil {
		serverError(w, err)
		return
	}
	if owned != len(windows) {
		write(w, response{Code: 404, Message: "所选账号窗口不存在"})
		return
	}
	rows, err := tx.Query(ctx, `select id from live_lottery_tasks where user_id=$1 and window_id=any($2)
		and status in ('waiting','prepared','joined') order by id for update`, owner, windows)
	if err != nil {
		serverError(w, err)
		return
	}
	tasks, err := pgx.CollectRows(rows, pgx.RowTo[int64])
	if err == nil && len(tasks) > 0 {
		err = stopLiveLotteryMembers(ctx, tx, "user_id=$1 and id=any($2)", owner, tasks)
	}
	if err == nil {
		err = tx.Commit(ctx)
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: map[string]any{"taskIds": tasks}})
}

func (s *server) stopLiveLotteryRun(w http.ResponseWriter, r *http.Request, windows []int64) {
	batchID, ok := readID(body(r)["batchId"])
	if !ok {
		write(w, response{Code: 400, Message: "批量直播任务编号无效"})
		return
	}
	ctx := r.Context()
	owner := currentUser(r).UserID
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	filter := "user_id=$1 and batch_id=$2"
	args := []any{owner, batchID}
	if len(windows) > 0 {
		filter += " and window_id=any($3)"
		args = append(args, windows)
		var found int
		if err := tx.QueryRow(ctx, "select count(distinct window_id) from live_lottery_tasks where "+filter, args...).Scan(&found); err != nil {
			serverError(w, err)
			return
		}
		if found != len(windows) {
			write(w, response{Code: 404, Message: "所选窗口不在此批直播任务中"})
			return
		}
	}
	if err := stopLiveLotteryMembers(ctx, tx, filter, args...); err != nil {
		serverError(w, err)
		return
	}
	run, err := readLiveLotteryRun(ctx, tx, owner, 0, &batchID)
	if err != nil {
		serverError(w, err)
		return
	}
	if len(run.Tasks) == 0 {
		write(w, response{Code: 404, Message: "批量直播任务不存在"})
		return
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: run})
}

func stopLiveLotteryMembers(ctx context.Context, tx pgx.Tx, filter string, args ...any) error {
	rows, err := tx.Query(ctx, `select id,task_type,schedule_deadline,progress from live_lottery_tasks
		where `+filter+` and status in ('waiting','prepared','joined') order by id for update`, args...)
	if err != nil {
		return err
	}
	tasks, err := pgx.CollectRows(rows, func(row pgx.CollectableRow) (liveLotteryTask, error) {
		var task liveLotteryTask
		err := row.Scan(&task.ID, &task.TaskType, &task.ScheduleDeadline, &task.Progress)
		return task, err
	})
	if err != nil {
		return err
	}
	now := time.Now().UTC()
	for _, task := range tasks {
		if task.Progress == nil || task.Progress.Fill == nil {
			continue
		}
		task.finishRest(now)
		if _, err := tx.Exec(ctx, `update live_lottery_tasks set progress=$2 where id=$1`, task.ID, task.Progress); err != nil {
			return err
		}
	}
	_, err = tx.Exec(ctx, `with active as materialized (
		select id,activity_id,coalesce(active_activity_kind,task_type) as activity_kind from live_lottery_tasks
		where `+filter+` and status in ('waiting','prepared','joined')
	), stopped as (
		update live_lottery_tasks l set status='stopped',activity_id=null,web_rid=null,room_id=null,end_time=null,active_activity_kind=null,
			progress=l.progress-'resumeAt'-'restStartedAt'-'fill'-'afterDrawUntil'-'restCloseBrowser',
			active_rest_template=null,pending_template_sync=null,match_assignment=null,updated_at=now()
			from active where l.id=active.id
			returning active.id,active.activity_id,active.activity_kind
		)
		update live_lottery_attempts a set status='stopped',updated_at=now()
		from stopped s where a.task_id=s.id and a.activity_id=s.activity_id and a.task_type=s.activity_kind
		and a.status in ('prepared','joined')`, args...)
	return err
}
