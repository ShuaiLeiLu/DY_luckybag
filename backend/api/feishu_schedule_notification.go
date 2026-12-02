package main

import (
	"context"
	"errors"
	"fmt"
	"log"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
)

type liveScheduleNoticePlan struct {
	Name        string
	Template    string
	Groups      []string
	StartMinute int
	EndMinute   int
	WindowCount int
	Unavailable int
}

func scheduleNoticePlan(plan taskSchedule, template string) liveScheduleNoticePlan {
	if template == "" {
		template = "-"
	}
	return liveScheduleNoticePlan{Name: plan.Name, Template: template, StartMinute: plan.StartMinute, EndMinute: plan.EndMinute}
}

func skipLiveScheduleRun(ctx context.Context, tx pgx.Tx, plan taskSchedule, notice liveScheduleNoticePlan, now, deadline time.Time, reason string) error {
	runID, err := writeTaskScheduleRun(ctx, tx, plan.ID, taskScheduleDay(now), deadline, "skipped", reason)
	if err != nil {
		return err
	}
	return queueScheduleFeishu(ctx, tx, runID, plan.UserID, "start", notice.startMessage(now, reason), "")
}

func (plan liveScheduleNoticePlan) header(title string, started time.Time) string {
	groups := strings.Join(plan.Groups, "、")
	if groups == "" {
		groups = "-"
	}
	return fmt.Sprintf("%s\n任务：%s\n模板：%s\n分组：%s\n计划时段：%02d:%02d-%02d:%02d\n启动时间：%s",
		title, feishuTextLiteral.Replace(plan.Name), feishuTextLiteral.Replace(plan.Template), feishuTextLiteral.Replace(groups),
		plan.StartMinute/60, plan.StartMinute%60, plan.EndMinute/60, plan.EndMinute%60,
		started.In(beijingZone).Format("2006/1/2 15:04:05"))
}

func (plan liveScheduleNoticePlan) startMessage(at time.Time, reason string) string {
	message := plan.header("定时任务启动通知", at)
	if reason != "" {
		return fmt.Sprintf("%s\n启动结果：启动失败\n已派发窗口：0\n失败原因：%s", message, feishuTextLiteral.Replace(reason))
	}
	return fmt.Sprintf("%s\n启动结果：桌面已接收\n已派发窗口：%d\n未派发窗口：%d", message, plan.WindowCount, plan.Unavailable)
}

func queueScheduleFeishu(ctx context.Context, tx pgx.Tx, runID, userID int64, phase, message, statistics string) error {
	// While an end notice awaits desktop cleanup, settings may still change before delivery.
	_, err := tx.Exec(ctx, `insert into local_schedule_feishu_notices(user_id,run_id,phase,message,statistics,cleanup_session_hash,cleanup_deadline)
		select $1,$2,$3,$4,$5,r.live_session_hash,r.live_seen_at+($7::double precision*interval '1 second')
		from users u left join json_store s on s.username=u.username and s.store_key=$6
		left join local_task_schedule_runs r on r.id=$2 and $3='end' and r.live_wait_for_worker_stop
		where u.id=$1 and (
			r.live_seen_at>now()-($7::double precision*interval '1 second')
			or ((case when $3='start' then `+scheduleStartNotificationSetting+`
				else `+scheduleEndNotificationSetting+` or `+scheduleStatisticsNotificationSetting+` end)
				and jsonb_typeof(s.value->'feishuWebhook')='string' and s.value->>'feishuWebhook'<>'')
		)
		on conflict(run_id,phase) do nothing`, userID, runID, phase, message, statistics, notificationSettingsKey, liveScheduleHeartbeat.Seconds())
	return err
}

func queueLiveScheduleFinish(ctx context.Context, tx pgx.Tx, runID int64, state, reason string, finished time.Time) error {
	var userID int64
	var plan *liveScheduleNoticePlan
	var started, dispatchUntil *time.Time
	err := tx.QueryRow(ctx, `select s.user_id,r.live_notify_plan,r.live_started_at,r.live_dispatch_until
		from local_task_schedule_runs r join local_task_schedules s on s.id=r.schedule_id where r.id=$1`,
		runID).Scan(&userID, &plan, &started, &dispatchUntil)
	if err != nil || plan == nil {
		return err
	}
	if started == nil {
		at := finished
		if dispatchUntil != nil {
			at = dispatchUntil.Add(-liveScheduleDispatchTimeout)
		}
		return queueScheduleFeishu(ctx, tx, runID, userID, "start", plan.startMessage(at, reason), "")
	}
	status := "已结束"
	if state == "interrupted" {
		status = "已中断"
	}
	message := fmt.Sprintf("%s\n结束状态：%s\n结束原因：%s\n结束时间：%s\n运行时长：%d 分钟",
		plan.header("定时任务结束通知", *started), status, feishuTextLiteral.Replace(reason),
		finished.In(beijingZone).Format("2006/1/2 15:04:05"), int64(max(0, finished.Sub(*started).Minutes())))
	statistics, err := liveScheduleFeishuStatistics(ctx, tx, runID)
	if err != nil {
		return err
	}
	return queueScheduleFeishu(ctx, tx, runID, userID, "end", message, statistics)
}

func liveScheduleFeishuStatistics(ctx context.Context, tx pgx.Tx, runID int64) (string, error) {
	var windows, lotteryJoins, lotteryWins, redJoins, redWins int64
	var earned, spent, net string
	err := tx.QueryRow(ctx, `with totals as (
		select count(distinct l.window_id) as windows,
			count(*) filter (where a.task_type='lottery') as lottery_joins,
			count(*) filter (where a.task_type='lottery' and a.status='won') as lottery_wins,
			count(*) filter (where a.task_type='redBag') as red_joins,
			count(*) filter (where a.task_type='redBag' and a.status='won') as red_wins,
			coalesce(sum(case a.prize_kind when 'diamond' then a.prize_quantity::numeric
				when 'gift' then a.prize_quantity::numeric * a.gift_unit_diamond end)
				filter (where a.status='won'),0) as earned,
			coalesce(sum(a.confirmed_diamond_cost),0) as spent
		from live_lottery_tasks l left join live_lottery_attempts a
			on a.task_id=l.id and a.user_id=l.user_id and a.joined_at is not null
		where l.schedule_run_id=$1)
		select windows,lottery_joins,lottery_wins,red_joins,red_wins,earned::text,spent::text,(earned-spent)::text from totals`,
		runID).Scan(&windows, &lotteryJoins, &lotteryWins, &redJoins, &redWins, &earned, &spent, &net)
	if err != nil {
		return "", err
	}
	if windows == 0 {
		return "本次任务统计：暂无可用数据", nil
	}
	rate := func(wins, joins int64) float64 {
		return float64(wins) * 100 / float64(max(joins, 1))
	}
	return fmt.Sprintf("===本次定时任务统计===\n统计窗口：%d 个\n福袋：参与 %d 次，中奖 %d 次（%.2f%%）\n红包：参与 %d 次，中奖 %d 次（%.2f%%）\n总参与：%d 次\n总中奖：%d 次\n获得：%s 钻\n消耗：%s 钻\n净收益：%s 钻",
		windows, lotteryJoins, lotteryWins, rate(lotteryWins, lotteryJoins), redJoins, redWins, rate(redWins, redJoins),
		lotteryJoins+redJoins, lotteryWins+redWins, earned, spent, net), nil
}

func (s *server) runScheduleFeishuNotices(ctx context.Context) {
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			if err := s.deliverScheduleFeishuNotice(ctx); err != nil && !errors.Is(err, pgx.ErrNoRows) {
				log.Printf("scheduled Feishu notifications: %v", err)
			}
		}
	}
}

func (s *server) deliverScheduleFeishuNotice(ctx context.Context) error {
	ctx, cancel := context.WithTimeout(ctx, 6*time.Second)
	defer cancel()
	var runID int64
	var username, phase, message, statistics string
	// Remove the event before the external request. A lost response must not duplicate a group message.
	err := s.db.QueryRow(ctx, `with next as (
		select id from local_schedule_feishu_notices where cleanup_deadline is null or cleanup_deadline<=now()
		order by id limit 1 for update skip locked
	), claimed as (
		delete from local_schedule_feishu_notices n using next where n.id=next.id returning n.*
	) select c.run_id,u.username,c.phase,c.message,c.statistics from claimed c join users u on u.id=c.user_id`).
		Scan(&runID, &username, &phase, &message, &statistics)
	if err != nil {
		return err
	}
	settings, err := s.readNotificationSettings(ctx, username)
	if errors.Is(err, pgx.ErrNoRows) {
		return nil
	}
	if err != nil {
		return err
	}
	if (phase == "start" && !settings.ScheduleStart) || (phase == "end" && !settings.ScheduleEnd && !settings.ScheduleStats) {
		return nil
	}
	address, valid := readFeishuWebhook(settings.FeishuWebhook)
	if !valid || address == "" {
		return nil
	}
	if statistics != "" && settings.ScheduleStats {
		message += "\n" + statistics
	}
	if !postFeishuText(ctx, feishuHTTPClient, address, message) {
		log.Printf("scheduled Feishu notification failed for run %d (%s)", runID, phase)
	}
	return nil
}
