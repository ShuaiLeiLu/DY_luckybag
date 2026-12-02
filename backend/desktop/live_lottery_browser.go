package main

import (
	"context"
	"errors"
	"math"
	"math/rand/v2"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"sync/atomic"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const lotteryJoinText = "一键发评论参与福袋"
const lotteryCommentWait = 30 * time.Second
const lotteryCommentClickDelay = 200 * time.Millisecond
const lotteryCommentRefreshDelay = 1500 * time.Millisecond
const lotteryCommentRefreshWait = 5 * time.Second
const lotteryLossReceiptWait = 3 * time.Second
const lotteryPrizeReceiptWait = 3 * time.Second
const lotteryInsufficientBalanceStatus = "insufficientBalance"

var lotteryClubEnrollment = regexp.MustCompile(`^加入粉丝团\s*(?:1\s*钻(?:石)?|[（(]\s*1\s*钻(?:石)?\s*[）)])$`)

type browserTaskPreparation struct {
	spendDiamonds       int64
	redBag              *redBagParticipation
	joinedAt            time.Time
	receiptSource       string
	platformReceiptHash string
}

type browserTaskAdvance func(stage string, preparation browserTaskPreparation) apiResponse

type lotteryBrowserResult struct {
	status              string
	message             string
	prize               *lotteryBrowserPrize
	receiptSource       string
	platformReceiptHash string
	retryRoomNavigation bool
	reportMatchMessage  bool
}

func failedActivityRoomNavigation(err error) lotteryBrowserResult {
	if errors.Is(err, errPlaywrightPage) {
		return lotteryBrowserResult{
			status:              "skip",
			message:             "直播间跳转失败，更换直播间",
			retryRoomNavigation: true,
			reportMatchMessage:  true,
		}
	}
	return lotteryBrowserResult{
		status:  "skip",
		message: "直播间未加载",
	}
}

type lotteryBrowserPrize struct {
	Kind     string `json:"kind"`
	Name     string `json:"name,omitempty"`
	Quantity int64  `json:"quantity"`
}

func roomVerificationOutcome() lotteryBrowserResult {
	return lotteryBrowserResult{status: roomVerificationStatus, message: "直播间出现滑块验证，请检查账号窗口。"}
}

func roomShowsInsufficientBalance(page playwright.Page) bool {
	value, err := page.Evaluate(`() => {
		const text = document.querySelector('#recharge-web')?.innerText;
		return /钻石余额不足|余额不足\s*[，,]?\s*请(先)?充值/.test(text);
	}`)
	return err == nil && value == true
}

func (bounds *activityTimingRange) sampleSeconds() (int64, bool) {
	if bounds == nil {
		return 0, true
	}
	if bounds.Minimum < 0 || bounds.Maximum < 0 {
		return 0, false
	}
	width := float64(bounds.Maximum - bounds.Minimum + 1)
	return bounds.Minimum + int64(math.Floor(rand.Float64()*width)), true
}

func waitBeforeActivityPanel(ctx context.Context, bounds *activityTimingRange, expires time.Time) bool {
	seconds, valid := bounds.sampleSeconds()
	return valid && (seconds == 0 || waitLotteryTick(ctx, min(time.Duration(seconds)*time.Second, time.Until(expires)))) &&
		ctx.Err() == nil && time.Now().Before(expires)
}

type lotteryPanelSample struct {
	lotteryPanelStats
	readAt time.Time
}

func (sample lotteryPanelSample) drawReadTime(confirmedAt time.Time) time.Time {
	const gracePeriod = 5 * time.Second
	const expiredCountdownWait = 5 * time.Minute
	drawAt := sample.readAt.Add(time.Duration(*sample.CountdownSeconds) * time.Second)
	if !drawAt.After(confirmedAt) {
		drawAt = confirmedAt.Add(expiredCountdownWait)
	}
	return drawAt.Add(gracePeriod)
}

func inspectLotteryPanel(ctx context.Context, panel playwright.Locator, deadline time.Time) (lotteryPanelSample, bool) {
	samples := make([]lotteryPanelSample, 0, 3)
	for i := 0; i < 3; i++ {
		remaining := time.Until(deadline)
		if ctx.Err() != nil || remaining <= 0 {
			return lotteryPanelSample{}, false
		}
		timeout := playwright.Float(max(1, float64(min(remaining, 500*time.Millisecond).Milliseconds())))
		if body, err := panel.InnerText(playwright.LocatorInnerTextOptions{Timeout: timeout}); err == nil {
			if stats := readLotteryPanelStats(body); stats.CountdownSeconds != nil {
				samples = append(samples, lotteryPanelSample{lotteryPanelStats: stats, readAt: time.Now()})
			}
		}
		if i < 2 && !waitLotteryTick(ctx, min(700*time.Millisecond, time.Until(deadline))) {
			return lotteryPanelSample{}, false
		}
	}
	if len(samples) == 0 {
		return lotteryPanelSample{}, false
	}
	slices.SortStableFunc(samples, func(first, second lotteryPanelSample) int {
		return *first.CountdownSeconds - *second.CountdownSeconds
	})
	return samples[len(samples)/2], true
}

func belowLotterySecondInspectMinimum(stats lotteryPanelStats, minimum *float64) bool {
	if minimum == nil || stats.Participants == nil || stats.BagCount == nil || *stats.Participants <= 0 || *stats.BagCount <= 0 {
		return false
	}
	return float64(*stats.BagCount)/float64(*stats.Participants) < *minimum
}

func runBrowserLottery(ctx context.Context, page playwright.Page, room taskRoom, timeoutSeconds int64, advance browserTaskAdvance) lotteryBrowserResult {
	skip := func(message string) lotteryBrowserResult {
		return lotteryBrowserResult{status: "skip", message: message}
	}
	unconfirmed := func(message string) lotteryBrowserResult {
		return lotteryBrowserResult{status: "unconfirmed", message: message}
	}
	expires := time.Unix(room.EndTime, 0)
	destination := liveHome + room.WebRID
	remaining := time.Until(expires)
	if remaining <= 0 || !liveRoomID.MatchString(room.RoomID) {
		return skip("活动已结束或缺少房间编号")
	}
	observation := observeLotteryRoom(page, room.RoomID)
	defer page.RemoveListener("requestfinished", observation.onFinished)
	platform := observeLotteryPlatformReceipts(page, room.RoomID, room.LotteryID, room.EndTime)
	defer page.RemoveListener("requestfinished", platform.onFinished)
	if timeoutSeconds <= 0 {
		timeoutSeconds = 30
	}
	installEarlyTaskVideoOptimization(page, room.autoPauseLive)
	if err := navigatePlaywrightPage(page, destination, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateLoad,
		Timeout:   playwright.Float(max(1, min(remaining.Seconds(), float64(timeoutSeconds))*1000)),
	}); err != nil {
		return failedActivityRoomNavigation(err)
	}
	configureTaskVideoPlayback(page, destination, room.autoPauseLive)
	frame := page.MainFrame()
	var navigated atomic.Bool
	onNavigate := func(changed playwright.Frame) {
		if changed == frame {
			navigated.Store(true)
		}
	}
	page.OnFrameNavigated(onNavigate)
	defer page.RemoveListener("framenavigated", onNavigate)
	inRoom := func() bool {
		current, valid := officialLiveURL(page.URL())
		return ctx.Err() == nil && !page.IsClosed() && !navigated.Load() && valid && current == destination
	}
	var last playwright.Request
	var seen *browserLottery
	var liveType int
	sameActivity := func() bool {
		if next := observation.latestRequest(); next != last {
			last = next
			seen = readBrowserLotteryResponse(next)
			liveType = 0
			if seen != nil {
				liveType = browserLotteryType(seen.Conditions)
			}
		}
		return seen != nil && seen.ID == room.LotteryID && seen.DrawTime == room.EndTime
	}
	panel := page.Locator(lotteryPanelSelector)
	const joinedSelector = `xpath=.//div[text()="已参与"]`
	badge := panel.Locator(joinedSelector)
	button := panel.GetByText(lotteryJoinText, playwright.LocatorGetByTextOptions{Exact: playwright.Bool(true)})
	enroll := panel.GetByRole("button", playwright.LocatorGetByRoleOptions{Name: lotteryClubEnrollment})
	expectedType := browserFreeLotteryType
	if room.LotteryType != nil && *room.LotteryType == browserFansClubLotteryType {
		expectedType = browserFansClubLotteryType
	}
	if !waitBeforeActivityPanel(ctx, room.beforeJoinWait, expires) || !inRoom() {
		return skip("参与前等待结束时活动已不可用")
	}
	switch openTaskActivityPanel(ctx, page, destination, "lottery", expires, room.lotteryFindTimeoutSeconds) {
	case roomVerificationStatus:
		return roomVerificationOutcome()
	case activityIconClickFailed:
		return lotteryBrowserResult{status: "missingLottery", message: "直播间看不到福袋图标"}
	case activityPanelOpenFailed:
		return lotteryBrowserResult{status: "skip", message: "多次点击福袋后容器仍未出现，更换直播间", reportMatchMessage: true}
	case "visible":
	default:
		return skip("未打开当前福袋面板")
	}
	readyUntil := minTime(expires, time.Now().Add(lotteryCommentWait))
	preciseTarget, valid := room.preciseSecondJoin.sampleSeconds()
	if !valid {
		return skip("卡秒参与的时间范围无效")
	}
	var panelClock lotteryPanelSample
	already := false
	var spendDiamonds int64
	for {
		if !inRoom() || !time.Now().Before(expires) {
			return skip("直播间已切换或活动已结束")
		}
		if roomRequiresVerification(page) {
			return roomVerificationOutcome()
		}
		if !time.Now().Before(readyUntil) {
			return skip("未核对到可参与的同一福袋")
		}
		if sameActivity() {
			if liveType != 0 && liveType != expectedType {
				return skip("当前福袋与模板选择的类型不符")
			}
			if liveType == expectedType {
				already, _ = badge.IsVisible()
				if panelClock.CountdownSeconds == nil {
					if visible, _ := panel.IsVisible(); visible {
						stats, read := inspectLotteryPanel(ctx, panel, readyUntil)
						if !read {
							return skip("未获取到当前福袋的倒计时")
						}
						if !inRoom() || !sameActivity() || liveType != expectedType {
							return skip("读取面板期间福袋已更换")
						}
						if roomRequiresVerification(page) {
							return roomVerificationOutcome()
						}
						if !already && belowLotterySecondInspectMinimum(stats.lotteryPanelStats, room.secondInspectMinimum) {
							return skip("福袋面板概率低于二次筛选阈值")
						}
						panelClock = stats
						if !already && room.preciseSecondJoin != nil {
							ageSeconds := int64(time.Since(stats.readAt) / time.Second)
							delay := max(0, int64(*stats.CountdownSeconds)-ageSeconds-preciseTarget-1)
							if delay > 0 && !waitLotteryTick(ctx, min(time.Duration(delay)*time.Second, time.Until(expires))) {
								return skip("已停止等待卡秒参与")
							}
							_ = focusBrowserPage(page, false)
							readyUntil = minTime(expires, time.Now().Add(lotteryCommentWait))
						}
						continue
					}
					if !waitLotteryTick(ctx, min(150*time.Millisecond, time.Until(readyUntil))) {
						return skip("未获取到当前福袋的倒计时")
					}
					continue
				}
				if visible, _ := button.IsVisible(); visible || already {
					break
				}
				if expectedType == browserFansClubLotteryType {
					if visible, _ := enroll.IsVisible(); visible {
						spendDiamonds = 1
						break
					}
				}
			}
		}
		if !waitLotteryTick(ctx, min(150*time.Millisecond, time.Until(readyUntil))) {
			return skip("未核对到可参与的同一福袋")
		}
	}
	if draw := readLotteryDraw(panel, nil); draw != "" {
		return skip("面板仍显示上一轮开奖")
	}
	preparation := advance("prepared", browserTaskPreparation{spendDiamonds: spendDiamonds})
	if preparation.Code != 200 {
		return skip(preparation.Message)
	}
	deadline := room.browserTaskDeadline(preparation)
	if inRoom() && roomRequiresVerification(page) {
		return roomVerificationOutcome()
	}
	if !inRoom() || !sameActivity() || !time.Now().Before(deadline(expires)) {
		return unconfirmed("参与前房间或福袋已更换")
	}
	if liveType != expectedType {
		return unconfirmed("参与前未能确认当前福袋类型")
	}
	if spendDiamonds != 0 {
		_ = focusBrowserPage(page, false)
		joinedBeforeClick, _ := badge.IsVisible()
		commentBeforeClick, _ := button.IsVisible()
		if joinedBeforeClick || commentBeforeClick || !clickLotteryButton(enroll, deadline(expires)) {
			return unconfirmed("未完成已登记的粉丝团加入操作")
		}
		enrollUntil := minTime(expires, time.Now().Add(lotteryCommentWait))
		if !waitLotteryTick(ctx, min(2*time.Second, time.Until(deadline(enrollUntil)))) || !inRoom() || !sameActivity() || liveType != expectedType {
			return unconfirmed("加入后未能核对当前福袋")
		}
		if roomRequiresVerification(page) {
			return roomVerificationOutcome()
		}
		if !room.disableBalanceCheck && roomShowsInsufficientBalance(page) && inRoom() && sameActivity() && liveType == expectedType {
			return lotteryBrowserResult{status: lotteryInsufficientBalanceStatus}
		}
		for {
			if !inRoom() || !sameActivity() || liveType != expectedType || !time.Now().Before(deadline(enrollUntil)) {
				return unconfirmed("加入后未看到当前福袋的评论参与控件")
			}
			if roomRequiresVerification(page) {
				return roomVerificationOutcome()
			}
			if visible, _ := button.IsVisible(); visible {
				break
			}
			if visible, _ := panel.IsVisible(); !visible {
				if result := openRoomActivityPanel(page, destination, "lottery", deadline(enrollUntil)); result.Status == roomVerificationStatus {
					return roomVerificationOutcome()
				}
			}
			if !waitLotteryTick(ctx, min(150*time.Millisecond, time.Until(deadline(enrollUntil)))) {
				return unconfirmed("加入后未看到当前福袋的评论参与控件")
			}
		}
	}
	already, _ = badge.IsVisible()
	var participationClickAt time.Time
	if !already {
		commentUntil := minTime(expires, time.Now().Add(lotteryCommentWait))
		unavailable := func() string {
			if !inRoom() || !sameActivity() || liveType != expectedType {
				return "roomChanged"
			}
			if !time.Now().Before(deadline(commentUntil)) {
				return "unavailable"
			}
			if roomRequiresVerification(page) {
				return roomVerificationStatus
			}
			return ""
		}
		switch waitForActivityControl(ctx, deadline(commentUntil), unavailable, func() bool {
			return locatorVisible(badge) || locatorVisible(button)
		}) {
		case roomVerificationStatus:
			return roomVerificationOutcome()
		case "roomChanged":
			return unconfirmed("参与前房间或福袋已更换")
		case "visible":
		default:
			return unconfirmed("点击参与福袋失败")
		}
		switch unavailable() {
		case roomVerificationStatus:
			return roomVerificationOutcome()
		case "roomChanged":
			return unconfirmed("参与前房间或福袋已更换")
		case "unavailable":
			return unconfirmed("点击参与福袋失败")
		}
		already = locatorVisible(badge)
		if !already {
			_ = focusBrowserPage(page, false)
			participationClickAt = time.Now()
			if !clickActivityControl(button, deadline(commentUntil), 2500*time.Millisecond, lotteryCommentClickDelay) {
				return unconfirmed("点击参与福袋失败")
			}
			reopenAt := time.Now().Add(lotteryCommentRefreshDelay)
			confirmationUntil := reopenAt.Add(2 * lotteryCommentRefreshWait)
			if !reopenAt.Before(deadline(confirmationUntil)) || !waitLotteryTick(ctx, time.Until(reopenAt)) || !inRoom() || !sameActivity() || liveType != expectedType {
				return unconfirmed("检查参与状态失败")
			}
			if roomRequiresVerification(page) {
				return roomVerificationOutcome()
			}
			selector, _ := activityPanelSelectors("lottery")
			if !clickActivityControl(page.Locator(selector), deadline(confirmationUntil), lotteryCommentRefreshWait, lotteryCommentClickDelay) {
				return unconfirmed("检查参与状态失败")
			}
			ackUntil := minTime(confirmationUntil, time.Now().Add(lotteryCommentRefreshWait))
			switch waitForActivityControl(ctx, deadline(ackUntil), func() string {
				if !inRoom() || !sameActivity() || liveType != expectedType {
					return "roomChanged"
				}
				if !time.Now().Before(deadline(ackUntil)) {
					return "unavailable"
				}
				if roomRequiresVerification(page) {
					return roomVerificationStatus
				}
				return ""
			}, func() bool { return locatorVisible(badge) }) {
			case roomVerificationStatus:
				return roomVerificationOutcome()
			case "visible":
			default:
				return unconfirmed("检查参与状态失败")
			}
		}
	}
	if !inRoom() || !sameActivity() {
		return unconfirmed("未看到当前福袋的已参与标记")
	}
	confirmedAt := time.Now()
	joinedAt := confirmedAt
	joinedSource, joinedPlatformHash := "dom", ""
	if !participationClickAt.IsZero() {
		if hash, at, ok := platform.waitJoined(ctx, participationClickAt, deadline(minTime(expires, confirmedAt.Add(8*time.Second)))); ok && at.Before(expires) {
			joinedSource, joinedPlatformHash, joinedAt = "platform", hash, at
		}
	}
	if !joinedAt.Before(expires) {
		return unconfirmed("福袋截止后出现参与标记，缺少截止前的参与回执")
	}
	joinedPanel := confirmedRoomPanel(frame, lotteryPanelSelector, joinedSelector)
	defer func() {
		if joinedPanel != nil {
			_ = joinedPanel.Dispose()
		}
	}()
	if joinedPanel == nil && joinedPlatformHash != "" {
		if candidate, err := frame.QuerySelector(lotteryPanelSelector); err == nil {
			joinedPanel = candidate
		}
	}
	if joinedPanel == nil {
		if joinedSource == "dom" {
			return unconfirmed("无法确认显示已参与的福袋面板")
		}
	} else {
		if !inRoom() || !sameActivity() || !roomPanelStillCurrent(joinedPanel, lotteryPanelSelector) {
			return unconfirmed("确认参与时福袋面板已更换")
		}
	}
	observation.watchDrawReplies()
	if result := advance("joined", browserTaskPreparation{
		joinedAt: joinedAt, receiptSource: joinedSource, platformReceiptHash: joinedPlatformHash,
	}); result.Code != 200 {
		return unconfirmed("本机未能保存参与确认")
	}
	draw := roomDrawObservation{
		activity: observation, expires: expires, joinedPanel: joinedPanel, panelSelector: lotteryPanelSelector,
		matchResponse: func(reply playwright.Request) (bool, bool) {
			info, empty := readBrowserLotterySnapshot(reply)
			return info != nil && info.ID == room.LotteryID && info.DrawTime == room.EndTime, empty
		},
	}
	drawReadAt := panelClock.drawReadTime(confirmedAt)
	if drawReadAt.Before(expires) {
		drawReadAt = expires
	}
	drawUntil := drawReadAt.Add(20 * time.Second)
	var lossCheckUntil time.Time
	reopened := false
	activeDrawQueried := false
	var reopenedAt float64
	var lastBeforeReopen playwright.Request
	for time.Now().Before(deadline(drawUntil)) && inRoom() && draw.mayRead() {
		if roomRequiresVerification(page) {
			return roomVerificationOutcome()
		}
		if !time.Now().Before(drawReadAt) {
			if result, ok := platform.settledSince(joinedAt); ok {
				return result
			}
			if !activeDrawQueried && !time.Now().Before(drawReadAt.Add(1500*time.Millisecond)) {
				activeDrawQueried = true
				if result, ok := platform.queryDrawRight(ctx, page, inRoom, joinedAt, minTime(deadline(drawUntil), time.Now().Add(8*time.Second))); ok {
					return result
				}
			}
			current := roomPanelStillCurrent(joinedPanel, lotteryPanelSelector)
			// Reopening may create a new panel. Bind it only after a fresh detail for the same activity.
			if !current && reopenedAt != 0 && !draw.cleared {
				fresh := observation.latestRequest()
				if fresh != nil && fresh != lastBeforeReopen && fresh.Timing().StartTime >= reopenedAt &&
					sameActivity() && liveType == expectedType && locatorVisible(panel) {
					candidate, err := panel.ElementHandle(playwright.LocatorElementHandleOptions{Timeout: playwright.Float(250)})
					if err == nil && candidate != nil {
						if roomPanelStillCurrent(candidate, lotteryPanelSelector) && inRoom() && draw.mayRead() && !draw.cleared {
							if joinedPanel != nil {
								_ = joinedPanel.Dispose()
							}
							joinedPanel, draw.joinedPanel = candidate, candidate
							lossCheckUntil = time.Time{}
							reopenedAt, current = 0, true
						} else {
							_ = candidate.Dispose()
						}
					}
				}
			}
			if !current && !reopened && locatorVisible(panel) {
				break
			}
			var result string
			if current {
				if lossCheckUntil.IsZero() {
					// The original waits for a loss before accepting the winning label.
					lossCheckUntil = time.Now().Add(lotteryLossReceiptWait)
				}
				result = readLotteryDraw(panel, joinedPanel)
			}
			if result != "" && (result != "won" || !time.Now().Before(lossCheckUntil)) {
				stillCurrent := func() bool {
					return inRoom() && roomPanelStillCurrent(joinedPanel, lotteryPanelSelector) && draw.mayRead()
				}
				var prize *lotteryBrowserPrize
				if result == "won" {
					if joinedPanel == nil {
						if candidate, err := panel.ElementHandle(playwright.LocatorElementHandleOptions{Timeout: playwright.Float(500)}); err == nil && candidate != nil {
							joinedPanel, draw.joinedPanel = candidate, candidate
						}
					}
					if joinedPanel != nil {
						prize = waitForLotteryPrize(ctx, joinedPanel, drawUntil, deadline, stillCurrent)
					}
				}
				if !stillCurrent() {
					break
				}
				if platformResult, ok := platform.waitSettled(ctx, joinedAt, minTime(deadline(drawUntil), time.Now().Add(5*time.Second))); ok && inRoom() {
					return platformResult
				}
				return lotteryBrowserResult{status: result, prize: prize, receiptSource: "dom"}
			}
			if visible, _ := panel.IsVisible(); !visible && !reopened && !draw.cleared {
				icon := page.Locator(".dVxrjT_h")
				if visible, _ := icon.IsVisible(); visible && inRoom() && draw.mayRead() && !draw.cleared {
					reopened = true
					lastBeforeReopen = observation.latestRequest()
					started := float64(time.Now().UnixMilli())
					if icon.Click(playwright.LocatorClickOptions{Timeout: playwright.Float(1200)}) == nil {
						reopenedAt = started
					}
				}
			}
		}
		if !waitLotteryTick(ctx, 250*time.Millisecond) {
			break
		}
	}
	if inRoom() && !time.Now().Before(drawReadAt) {
		if result, ok := platform.waitSettled(ctx, joinedAt, minTime(deadline(drawUntil), time.Now().Add(5*time.Second))); ok && inRoom() {
			return result
		}
	}
	return unconfirmed("未在当前福袋面板确认开奖")
}

func clickLotteryButton(button playwright.Locator, deadline time.Time) bool {
	return clickActivityControl(button, deadline, 2500*time.Millisecond, 0)
}

func readLotteryDraw(panel playwright.Locator, joinedPanel playwright.ElementHandle) string {
	visible := func(text string) bool {
		if joinedPanel != nil {
			return visibleLotteryElementText(joinedPanel, "text="+strconv.Quote(text)) != ""
		}
		shown, _ := panel.GetByText(text, playwright.LocatorGetByTextOptions{Exact: playwright.Bool(true)}).IsVisible()
		return shown
	}
	won, lost := visible("恭喜你！"), visible("没抽中福袋")
	if won && !lost {
		return "won"
	}
	if lost && !won {
		return "lost"
	}
	return ""
}

var lotteryDiamondPrizeText = regexp.MustCompile(`^获得 *([0-9]+) *钻`)

func waitForLotteryPrize(ctx context.Context, panel playwright.ElementHandle, drawUntil time.Time, deadline func(time.Time) time.Time, stillCurrent func() bool) *lotteryBrowserPrize {
	for _, read := range []func(playwright.ElementHandle) *lotteryBrowserPrize{readLotteryItemPrize, readLotteryDiamondPrize} {
		until := minTime(time.Now().Add(lotteryPrizeReceiptWait), drawUntil)
		for time.Now().Before(deadline(until)) {
			if !stillCurrent() {
				return nil
			}
			if prize := read(panel); prize != nil {
				return prize
			}
			if !waitLotteryTick(ctx, min(150*time.Millisecond, time.Until(deadline(until)))) {
				return nil
			}
		}
	}
	return nil
}

func readLotteryItemPrize(panel playwright.ElementHandle) *lotteryBrowserPrize {
	name := visibleLotteryElementText(panel, ".KAiGrPfN")
	if name == "" || len([]rune(name)) > 160 || strings.ContainsRune(name, 0) {
		return nil
	}
	return &lotteryBrowserPrize{Kind: "item", Name: name, Quantity: 1}
}

func readLotteryDiamondPrize(panel playwright.ElementHandle) *lotteryBrowserPrize {
	text := visibleLotteryElementText(panel, `xpath=.//div[contains(text(),"获得") and contains(text(),"钻")]`)
	if text == "" {
		return nil
	}
	match := lotteryDiamondPrizeText.FindStringSubmatch(strings.Join(strings.Fields(text), " "))
	if len(match) == 0 {
		// The original distinguishes a diamond receipt without a readable amount from a missing prize.
		return &lotteryBrowserPrize{Kind: "diamond"}
	}
	quantity, err := strconv.ParseInt(match[1], 10, 64)
	if err != nil || quantity > 1_000_000_000 {
		return nil
	}
	return &lotteryBrowserPrize{Kind: "diamond", Quantity: quantity}
}

func visibleLotteryElementText(panel playwright.ElementHandle, selector string) string {
	nodes, err := panel.QuerySelectorAll(selector)
	if err != nil {
		return ""
	}
	for _, node := range nodes {
		defer node.Dispose()
	}
	for _, node := range nodes {
		if visible, _ := node.IsVisible(); visible {
			text, _ := node.InnerText()
			return strings.TrimSpace(text)
		}
	}
	return ""
}

func waitLotteryTick(ctx context.Context, delay time.Duration) bool {
	return waitLotteryEvent(ctx, delay, nil)
}

func waitLotteryEvent(ctx context.Context, delay time.Duration, event <-chan struct{}) bool {
	timer := time.NewTimer(delay)
	defer timer.Stop()
	select {
	case <-ctx.Done():
		return false
	case <-event:
		return true
	case <-timer.C:
		return true
	}
}

func minTime(first, second time.Time) time.Time {
	if first.Before(second) {
		return first
	}
	return second
}
