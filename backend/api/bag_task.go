package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"slices"
	"time"

	"github.com/jackc/pgx/v5"
)

const (
	localBagMode       = "localTest"
	localBagActivities = 4
	localBagStepDelay  = time.Second
	localTaskColumns   = "id,template_id,template_name,status,started_at,updated_at,progress,schedule_run_id,schedule_group"
)

type localBagActivity struct {
	ID             string               `json:"id"`
	Room           string               `json:"room"`
	Slot           string               `json:"slot"`
	Subtype        string               `json:"subtype,omitempty"`
	Stage          string               `json:"stage"`
	Receipt        string               `json:"receipt,omitempty"`
	Prize          string               `json:"prize,omitempty"`
	AverageDiamond *float64             `json:"averageDiamond,omitempty"`
	SkipReason     string               `json:"skipReason,omitempty"`
	RedBagMetrics  *localRedBagMetrics  `json:"redBagMetrics,omitempty"`
	LotteryMetrics *localLotteryMetrics `json:"lotteryMetrics,omitempty"`
}

type localLotteryMetrics struct {
	RemainingSeconds int     `json:"remainingSeconds"`
	OnlineTotal      int     `json:"onlineTotal"`
	LuckyCount       int     `json:"luckyCount"`
	HitRate          float64 `json:"hitRate"`
}

var localLotteryFixtures = [...]localLotteryMetrics{
	{RemainingSeconds: 70, OnlineTotal: 120, LuckyCount: 10, HitRate: 3.5},
	{RemainingSeconds: 95, OnlineTotal: 450, LuckyCount: 20, HitRate: 10},
	{RemainingSeconds: 120, OnlineTotal: 1000, LuckyCount: 30, HitRate: 15},
	{RemainingSeconds: 150, OnlineTotal: 1500, LuckyCount: 50, HitRate: 20},
}

type localRedBagMetrics struct {
	Copies           int     `json:"copies"`
	TotalDiamonds    float64 `json:"totalDiamonds"`
	RemainingSeconds int     `json:"remainingSeconds"`
}

type localBagProgress struct {
	localBagRunProgress
	Reason string                `json:"reason,omitempty"`
	Cycle  *localBagCycle        `json:"cycle,omitempty"`
	Round  *localBagRoundWindow  `json:"round,omitempty"`
	Fill   *localBagRestProgress `json:"fill,omitempty"`
}

type localBagRunProgress struct {
	Kind                 string             `json:"kind,omitempty"`
	MatchStatus          string             `json:"matchStatus,omitempty"`
	State                bagRoundState      `json:"state"`
	Activities           []localBagActivity `json:"activities"`
	Joined               int64              `json:"joined"`
	Spent                int64              `json:"spent"`
	AccountRunTime       int64              `json:"accountRunTimeMs,omitempty"`
	AccountRunTimeStart  int64              `json:"accountRunTimeStartMs,omitempty"`
	AccountJoinedStart   int64              `json:"accountJoinedStart,omitempty"`
	AccountActivityStart int                `json:"accountActivityStart,omitempty"`
	PeerStart            *localBagPeerStart `json:"peerStart,omitempty"`
	Archive              *localBagKindRun   `json:"archive,omitempty"`
	Namespace            string             `json:"namespace,omitempty"`
}

type localBagCycle struct {
	localBagRoundWindow
	Completed     int64      `json:"completed"`
	ResumeAt      *time.Time `json:"resumeAt,omitempty"`
	RestStartedAt *time.Time `json:"restStartedAt,omitempty"`
	Filling       bool       `json:"filling,omitempty"`
}

type localBagRoundWindow struct {
	StartedAt     time.Time `json:"startedAt"`
	ActivityStart int       `json:"activityStart"`
	MatchStart    int       `json:"matchStart,omitempty"`
	JoinedStart   int64     `json:"joinedStart"`
	SpentStart    int64     `json:"spentStart"`
	ElapsedMs     int64     `json:"elapsedMs,omitempty"`
}

type localBagRestProgress struct {
	localBagRoundWindow
	localBagRunProgress
	TemplateID   int64  `json:"templateId,omitempty"`
	TemplateName string `json:"templateName"`
}

type localBagRestTemplate struct {
	ID     int64           `json:"id,omitempty"`
	Name   string          `json:"name"`
	Config json.RawMessage `json:"config"`
}

type localBagAccountUsage struct {
	activities []localBagActivity
	joined     int64
	runTime    int64
	spent      int64
}

type localBagTask struct {
	ID            int64            `json:"id"`
	TemplateID    int64            `json:"templateId"`
	TemplateName  string           `json:"templateName"`
	Status        string           `json:"status"`
	StartedAt     time.Time        `json:"startedAt"`
	UpdatedAt     time.Time        `json:"updatedAt"`
	Progress      localBagProgress `json:"progress"`
	ScheduleRun   *int64           `json:"scheduleRunId,omitempty"`
	ScheduleGroup *string          `json:"scheduleGroup,omitempty"`
	activeRest    *localBagRestTemplate
}

func scanLocalBagTask(row pgx.Row, extra ...any) (localBagTask, error) {
	var task localBagTask
	fields := []any{&task.ID, &task.TemplateID, &task.TemplateName, &task.Status, &task.StartedAt, &task.UpdatedAt, &task.Progress, &task.ScheduleRun, &task.ScheduleGroup}
	err := row.Scan(append(fields, extra...)...)
	return task, err
}

var errLocalBagConfig = errors.New("task configuration must be an object")

func createLocalBagTask(ctx context.Context, db templateReferenceReader, user localUser, template taskTemplate, now time.Time, runID *int64, group *string, deadline *time.Time) (localBagTask, error) {
	config, err := decodeLocalBagConfig(template.Payload)
	if err != nil {
		return localBagTask{}, errLocalBagConfig
	}
	progress := localBagProgress{localBagRunProgress: newLocalBagRun(config)}
	window := progress.beginRound(now)
	var rest *localBagRestTemplate
	if _, ok := config["cycleCount"].(map[string]any); ok {
		progress.Cycle = &localBagCycle{localBagRoundWindow: window}
		rest, err = loadLocalRestTemplate(ctx, db, user.UserName, config)
		if err != nil {
			return localBagTask{}, err
		}
	}
	return scanLocalBagTask(db.QueryRow(ctx, `insert into test_bag_tasks
        (user_id,template_id,template_name,config,status,started_at,updated_at,next_at,progress,rest_template,schedule_run_id,schedule_group,schedule_deadline)
        values($1,$2,$3,$4,'running',$5,$5,$5,$6,$7,$8,$9,$10) returning `+localTaskColumns,
		user.UserID, template.ID, template.Name, template.Payload, now, progress, rest, runID, group, deadline))
}

func loadLocalRestTemplate(ctx context.Context, db templateReferenceReader, username string, config map[string]any) (*localBagRestTemplate, error) {
	mode, _ := config["cycleRestType"].(map[string]any)
	reference := restTemplateReference(config)
	if bagJSONNumber(mode["value"]) != 3 || reference == "" {
		return nil, nil
	}
	id, _ := readID(reference)
	var template localBagRestTemplate
	err := db.QueryRow(ctx, "select t.id,t.name,t.payload "+resolveTemplateReferenceSQL, username, reference, id).
		Scan(&template.ID, &template.Name, &template.Config)
	if errors.Is(err, pgx.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	template.Config, err = normalizeLegacyTaskTemplate(template.Config, template.Name == "原有配置")
	if err != nil {
		return nil, err
	}
	if _, err := decodeLocalBagConfig(template.Config); err != nil {
		return nil, nil
	}
	return &template, nil
}

func newLocalBagRun(config map[string]any) localBagRunProgress {
	return localBagRunProgress{Kind: localBagKind(config), Activities: []localBagActivity{}}
}

func (run *localBagRunProgress) beginRound(now time.Time) localBagRoundWindow {
	run.MatchStatus = ""
	if run.Kind != "redBag" {
		run.State = newBagRound()
	}
	return localBagRoundWindow{
		StartedAt: now, ActivityStart: len(run.Activities), JoinedStart: run.Joined, SpentStart: run.Spent,
	}
}

func persistLocalBagStop(ctx context.Context, tx pgx.Tx, task *localBagTask, reason string, now time.Time) error {
	task.stop(reason)
	task.UpdatedAt = now.Truncate(time.Microsecond)
	_, err := tx.Exec(ctx, `update test_bag_tasks set status='stopped',next_at=null,updated_at=$2,progress=$3,active_rest_template=null where id=$1`,
		task.ID, task.UpdatedAt, task.Progress)
	return err
}

func decodeLocalBagConfig(raw json.RawMessage) (map[string]any, error) {
	var config map[string]any
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.UseNumber()
	if err := decoder.Decode(&config); err != nil {
		return nil, err
	}
	if config == nil {
		return nil, errors.New("missing task configuration")
	}
	return config, nil
}

func (run *localBagRunProgress) skipPendingActivity(start int) {
	if len(run.Activities) > start {
		last := &run.Activities[len(run.Activities)-1]
		if last.Stage == "discovered" {
			last.Stage = "skipped"
		}
	}
}

func (task *localBagTask) finish(reason string) {
	task.Status = "completed"
	task.Progress.Reason = reason
	task.Progress.skipPendingActivity(0)
	task.Progress.closeArchivedRound()
}

func (task *localBagTask) stop(reason string) {
	task.Status = "stopped"
	task.Progress.Reason = reason
	task.Progress.skipPendingActivity(0)
	if cycle := task.Progress.Cycle; cycle != nil {
		cycle.ResumeAt, cycle.RestStartedAt, cycle.Filling = nil, nil, false
	}
	if fill := task.Progress.Fill; fill != nil {
		fill.skipPendingActivity(0)
		fill.StartedAt = time.Time{}
	}
	task.activeRest = nil
}

func (task *localBagTask) completeCycle(config map[string]any, now time.Time, reason string, hasFill bool) {
	progress := &task.Progress
	cycle := progress.Cycle
	if cycle == nil {
		task.finish(reason)
		return
	}
	progress.skipPendingActivity(cycle.ActivityStart)
	progress.closeArchivedRound()
	cycle.Completed++
	if bagSpendLimitReached(config["cycleCount"], float64(cycle.Completed)) {
		task.finish("cycleCount")
		return
	}
	progress.Reason = reason
	rest := localBagRestDuration(config, reason)
	if rest > 0 {
		cycle.RestStartedAt = &now
	}
	cycle.Filling = rest > 0 && hasFill
	if fill := progress.Fill; cycle.Filling && fill != nil {
		fill.resetAccountBaseline(0, localBagAccountUsage{})
	}
	resumeAt := now.Add(rest)
	if resumeAt.Equal(now) && progress.Joined == cycle.JoinedStart && now.Sub(cycle.StartedAt) < 3*time.Second {
		resumeAt = now.Add(3 * time.Second)
	}
	cycle.ResumeAt = &resumeAt
}

func localBagRestDuration(config map[string]any, reason string) time.Duration {
	value, _ := localBagRestSetting(config, reason)
	return value
}

func localBagRestSetting(config map[string]any, reason string) (time.Duration, bool) {
	field := map[string]string{
		"duration": "cycleSingleAccountDurationRest", "participation": "cycleParticipationCountRest",
		"winCount": "cycleWinStopRest", "noWinCount": "cycleNoWinCountRest",
	}[reason]
	rest, configured := config[field].(map[string]any)
	minutes, valid := optionalBagRangeNumber(rest["value"])
	if !bagJSONTruthy(rest["enabled"]) || !valid || minutes <= 0 {
		return 0, configured
	}
	// Use whole milliseconds, the unit used by the original deadline.
	const maxMillis = (1<<63 - 1) / int64(time.Millisecond)
	millis := min(float64(maxMillis), minutes*float64(time.Minute/time.Millisecond))
	return time.Duration(millis) * time.Millisecond, true
}

func (task *localBagTask) advance(config map[string]any, now time.Time, restTemplate *localBagRestTemplate) error {
	progress := &task.Progress
	window := task.currentRound()
	if cycle := progress.Cycle; cycle != nil {
		if cycle.ResumeAt != nil {
			if now.Before(*cycle.ResumeAt) {
				if task.activeRest != nil {
					restTemplate = task.activeRest
				}
				if cycle.Filling && restTemplate != nil {
					return task.advanceRestFill(now, restTemplate)
				}
				return nil
			}
			if fill := progress.Fill; cycle.Filling && fill != nil {
				fill.endRound(*cycle.ResumeAt)
			}
			task.activeRest = nil
			*cycle = localBagCycle{Completed: cycle.Completed, localBagRoundWindow: progress.beginRound(now)}
			progress.Reason = ""
		}
		window = cycle.localBagRoundWindow
	}
	elapsed := window.elapsed(now)
	var related localBagAccountUsage
	if fill := progress.Fill; fill != nil {
		related = fill.usageForKind(progress.Kind)
	}
	reason := progress.advanceRound(config, window, elapsed, related, fmt.Sprintf("test-%d", task.ID))
	if reason != "" {
		progress.AccountRunTime += elapsed
	}
	switch reason {
	case "":
	case "totalSpend", "noMatchingActivities", "accountParticipation", "accountDuration", "accountWins":
		task.finish(reason)
	default:
		task.completeCycle(config, now, reason, restTemplate != nil)
	}
	return nil
}

func (task *localBagTask) advanceRestFill(now time.Time, template *localBagRestTemplate) error {
	config, err := decodeLocalBagConfig(template.Config)
	if err != nil {
		return err
	}
	if task.Progress.Fill == nil {
		task.Progress.Fill = &localBagRestProgress{localBagRunProgress: newLocalBagRun(config)}
	}
	fill := task.Progress.Fill
	if kind := localBagKind(config); fill.Kind != kind {
		fill.endRound(now)
		fill.switchKind(kind, nil, now)
	}
	if fill.StartedAt.IsZero() {
		fill.localBagRoundWindow = fill.beginRound(now)
	}
	fill.TemplateID, fill.TemplateName = template.ID, template.Name
	elapsed := fill.localBagRoundWindow.elapsed(now)
	related := localBagAccountUsage{spent: task.Progress.usageForKind(fill.Kind).spent}
	if reason := fill.advanceRound(config, fill.localBagRoundWindow, elapsed, related, fmt.Sprintf("test-%d-fill", task.ID)); reason != "" {
		fill.endRound(now)
	}
	return nil
}

func (fill *localBagRestProgress) endRound(at time.Time) {
	if fill.StartedAt.IsZero() {
		return
	}
	fill.AccountRunTime += fill.localBagRoundWindow.elapsed(at)
	fill.skipPendingActivity(fill.ActivityStart)
	fill.localBagRoundWindow = localBagRoundWindow{}
	fill.closeArchivedRound()
}

func (run *localBagRunProgress) advanceRound(config map[string]any, window localBagRoundWindow, elapsed int64, related localBagAccountUsage, prefix string) string {
	activities := run.Activities[window.ActivityStart:]
	attemptStart := max(window.ActivityStart, window.MatchStart)
	attempt := run.Activities[attemptStart:]
	number := len(attempt)
	var active *localBagActivity
	settled := false
	if number > 0 {
		active = &attempt[number-1]
		settled = settleTestBagActivity(active, number)
	}
	if reason := run.accountStopReason(config, elapsed, related); reason != "" {
		return reason
	}
	joined := run.Joined - window.JoinedStart
	cycleSpent := run.Spent - window.SpentStart
	var plan bagPlan
	totalKey, cycleKey := "spendDiamond", "cycleSpendDiamond"
	if run.Kind == "redBag" {
		totalKey, cycleKey = "redBagSpendDiamond", "cycleRedBagSpendDiamond"
	} else {
		plan = resolveBagPlan(config)
	}
	if guard := resolveBagSpendGuard(plan, config, map[string]any{totalKey: float64(run.Spent + related.spent), cycleKey: float64(cycleSpent)}); guard != nil {
		return *guard + "Spend"
	}
	var round bagRoundResult
	if run.Kind == "redBag" {
		if reason := redBagRoundLimit(config, elapsed, joined); reason != "" {
			return reason
		}
	} else {
		round = evaluateBagRound(plan, run.State, elapsed, joined)
		if round.Round.Finished {
			run.State = round.State
			return *round.Round.Reason
		}
	}
	if reason := testBagOutcomeStopReason(config, activities); reason != "" {
		return reason
	}
	if settled {
		return ""
	}
	if run.Kind == "redBag" {
		return run.advanceRedBag(config, active, number, joined, prefix)
	}
	run.State = round.State
	scope := bagRoundRequestScope(plan, round.Round.Slot)
	if active != nil && active.Stage == "discovered" {
		if (scope == "freeOnly" && active.Slot == "paid") || (scope == "fansClubOnly" && active.Slot == "free") {
			active.Stage = "skipped"
			return ""
		}
		if reason := testLotterySkipReason(config, active.LotteryMetrics); reason != "" {
			active.Stage, active.SkipReason = "skipped", reason
			return ""
		}
		run.register(active)
		return ""
	}
	if number >= len(localLotteryFixtures) {
		return run.exhaustedMatch(joined)
	}
	slot := "free"
	if scope == "fansClubOnly" || (scope == "all" && number%2 == 1) {
		slot = "paid"
	}
	metrics := localLotteryFixtures[number]
	run.discover(prefix, localBagActivity{Slot: slot, LotteryMetrics: &metrics})
	return ""
}

func (run *localBagRunProgress) exhaustedMatch(joined int64) string {
	if joined > 0 {
		return "fixtureComplete"
	}
	run.MatchStatus = "no_match"
	return ""
}

func (run *localBagRunProgress) retryMatch(window *localBagRoundWindow) {
	if run.MatchStatus == "no_match" {
		run.MatchStatus = ""
		window.MatchStart = len(run.Activities)
	}
}

func (progress *localBagRunProgress) register(active *localBagActivity) {
	active.Stage, active.Receipt = "joined", active.ID+"-receipt"
	progress.Joined++
	if active.Slot == "paid" {
		progress.Spent++
	}
}

func (run *localBagRunProgress) discover(prefix string, candidate localBagActivity) {
	number := len(run.Activities) + 1
	if run.Namespace != "" {
		prefix += "-" + run.Namespace
	}
	candidate.ID = fmt.Sprintf("%s-%d", prefix, number)
	candidate.Room = fmt.Sprintf("测试直播间 %d", number)
	candidate.Stage = "discovered"
	run.Activities = append(run.Activities, candidate)
}

func (run *localBagRunProgress) advanceRedBag(config map[string]any, active *localBagActivity, number int, joined int64, prefix string) string {
	candidates := redBagTemplateSubtypes(config)
	if active != nil && active.Stage == "discovered" {
		if !slices.Contains(candidates, active.Subtype) {
			active.Stage = "skipped"
			return ""
		}
		if reason := testRedBagSkipReason(active, config); reason != "" {
			active.Stage, active.SkipReason = "skipped", reason
			return ""
		}
		run.register(active)
		return ""
	}
	if number >= max(len(candidates), localBagActivities) {
		return run.exhaustedMatch(joined)
	}
	subtype := candidates[number%len(candidates)]
	slot := "free"
	if paidRedBagSubtype(subtype) {
		slot = "paid"
	}
	fixture := localRedBagFixtures[number%len(localRedBagFixtures)]
	run.discover(prefix, localBagActivity{
		Slot: slot, Subtype: subtype, AverageDiamond: &fixture.average,
		RedBagMetrics: &localRedBagMetrics{
			Copies: fixture.copies, TotalDiamonds: fixture.average * float64(fixture.copies), RemainingSeconds: fixture.remainingSeconds,
		},
	})
	return ""
}

func (s *server) runLocalBagTasks(ctx context.Context) {
	ticker := time.NewTicker(250 * time.Millisecond)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			for i := 0; i < 16; i++ {
				stepCtx, cancel := context.WithTimeout(ctx, 3*time.Second)
				advanced, err := s.advanceLocalBagTask(stepCtx)
				cancel()
				if err != nil {
					log.Printf("local bag task: %v", err)
					break
				}
				if !advanced {
					break
				}
			}
		}
	}
}

func (s *server) advanceLocalBagTask(ctx context.Context) (bool, error) {
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return false, err
	}
	defer tx.Rollback(ctx)
	var raw json.RawMessage
	var restTemplate *localBagRestTemplate
	var deadline *time.Time
	var activeRest *localBagRestTemplate
	task, err := scanLocalBagTask(tx.QueryRow(ctx, "select "+localTaskColumns+`,config,rest_template,schedule_deadline,active_rest_template
		from test_bag_tasks where status='running' and next_at<=now()
		order by next_at,id limit 1 for update skip locked`), &raw, &restTemplate, &deadline, &activeRest)
	if errors.Is(err, pgx.ErrNoRows) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	now := time.Now()
	task.activeRest = activeRest
	if deadline != nil && !now.Before(*deadline) {
		task.stop("scheduleEnded")
	} else {
		config, err := decodeLocalBagConfig(raw)
		if err != nil {
			return false, err
		}
		if err := task.advance(config, now, restTemplate); err != nil {
			return false, err
		}
	}
	var next *time.Time
	if task.Status == "running" {
		stepAt := now.Add(localBagStepDelay)
		next = &stepAt
		if cycle := task.Progress.Cycle; cycle != nil && cycle.ResumeAt != nil && (!cycle.Filling || cycle.ResumeAt.Before(stepAt)) {
			next = cycle.ResumeAt
		}
		if deadline != nil && deadline.Before(*next) {
			next = deadline
		}
	}
	if _, err := tx.Exec(ctx, `update test_bag_tasks set status=$2,updated_at=$3,next_at=$4,progress=$5,active_rest_template=$6 where id=$1`,
		task.ID, task.Status, now, next, task.Progress, task.activeRest); err != nil {
		return false, err
	}
	return true, tx.Commit(ctx)
}
