package main

import (
	"context"
	"encoding/json"
	"errors"
	"regexp"
	"strconv"
	"strings"
	"sync/atomic"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const redBagIconSelector = ".redpacket-short-touch"
const redBagFrameSelector = "#short_touch_land_redpacket_land iframe"
const redBagFansClubFrameSelector = "#RightPanelLayout iframe:visible"

func runBrowserRedBag(ctx context.Context, page playwright.Page, room taskRoom, timeoutSeconds int64, advance browserTaskAdvance) lotteryBrowserResult {
	skip := func(message string) lotteryBrowserResult {
		return lotteryBrowserResult{status: "skip", message: message}
	}
	unconfirmed := func(message string) lotteryBrowserResult {
		return lotteryBrowserResult{status: "unconfirmed", message: message}
	}
	expires := time.Unix(room.EndTime, 0)
	destination := liveHome + room.WebRID
	started := time.Now()
	if !liveRoomID.MatchString(room.RoomID) || !liveRoomID.MatchString(room.RedBagID) || !started.Before(expires) {
		return skip("红包已结束或缺少活动编号")
	}
	observation := observeRoomActivity(page, room.RoomID, redBagDetailsPath)
	defer page.RemoveListener("requestfinished", observation.onFinished)
	if timeoutSeconds <= 0 {
		timeoutSeconds = 30
	}
	installEarlyTaskVideoOptimization(page, room.autoPauseLive)
	if err := navigatePlaywrightPage(page, destination, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateLoad,
		Timeout:   playwright.Float(max(1, min(expires.Sub(started).Seconds(), float64(timeoutSeconds))*1000)),
	}); err != nil {
		return failedActivityRoomNavigation(err)
	}
	configureTaskVideoPlayback(page, destination, room.autoPauseLive)
	main := page.MainFrame()
	var mainChanged atomic.Bool
	onMainNavigate := func(changed playwright.Frame) {
		if changed == main {
			mainChanged.Store(true)
		}
	}
	page.OnFrameNavigated(onMainNavigate)
	defer page.RemoveListener("framenavigated", onMainNavigate)
	if !waitBeforeActivityPanel(ctx, room.beforeJoinWait, expires) || mainChanged.Load() {
		return skip("领取前等待结束时活动已不可用")
	}
	switch openTaskActivityPanel(ctx, page, destination, "redBag", expires, room.redBagFindTimeoutSeconds) {
	case roomVerificationStatus:
		return roomVerificationOutcome()
	case activityIconClickFailed:
		return lotteryBrowserResult{status: "skip", message: "点击红包失败，更换直播间", reportMatchMessage: true}
	case activityPanelOpenFailed:
		return lotteryBrowserResult{status: "skip", message: "多次点击红包后仍未出现，更换直播间", reportMatchMessage: true}
	case "visible":
	default:
		return skip("未打开红包面板")
	}
	iframe := page.Locator(redBagFrameSelector)
	if count, err := iframe.Count(); err != nil || count != 1 {
		return skip("未识别出唯一红包面板")
	}
	element, err := iframe.ElementHandle(playwright.LocatorElementHandleOptions{Timeout: playwright.Float(1000)})
	if err != nil || element == nil {
		return skip("红包面板已更换")
	}
	defer element.Dispose()
	initialFrame, err := element.ContentFrame()
	if err != nil || initialFrame == nil {
		return skip("红包面板未加载")
	}
	initialDetail := observation.latestRequest()
	var initialFrameReloadAt atomic.Int64
	onInitialFrameNavigate := func(changed playwright.Frame) {
		if changed == initialFrame {
			initialFrameReloadAt.Store(time.Now().UnixMilli())
		}
	}
	page.OnFrameNavigated(onInitialFrameNavigate)
	defer page.RemoveListener("framenavigated", onInitialFrameNavigate)
	inLiveRoom := func() bool {
		current, valid := officialLiveURL(page.URL())
		return ctx.Err() == nil && !page.IsClosed() && !mainChanged.Load() && valid && current == destination
	}
	var last playwright.Request
	var matched bool
	var liveSubtype string
	sameActivity := func() bool {
		if next := observation.latestRequest(); next != last {
			last = next
			matched, liveSubtype = matchBrowserRedBag(browserRedBagRows(next), room.RedBagID, room.EndTime, started.Unix())
		}
		return matched
	}
	detailsCurrent := func() bool {
		if !sameActivity() {
			return false
		}
		if reloadedAt := initialFrameReloadAt.Load(); reloadedAt != 0 {
			return last.Timing().StartTime >= float64(reloadedAt)
		}
		return !initialFrame.IsDetached() || last != initialDetail
	}
	const countdownSelector = "x-view.count_down_canvas_container_exp"
	const claimSelector = `x-view.snatch_button_container[accessibility-label="抢"][user-interaction-enabled="true"]`
	panel := page.FrameLocator(redBagFrameSelector).Locator(redBagContentSelector)
	button := panel.Locator(claimSelector)
	unavailable := func() string {
		if !inLiveRoom() {
			return "roomChanged"
		}
		return roomUnavailableReason(page, destination, expires)
	}
	switch waitForActivityControl(ctx, minTime(expires, time.Now().Add(20*time.Second)), unavailable, func() bool { return locatorVisible(panel) }) {
	case roomVerificationStatus:
		return roomVerificationOutcome()
	case "visible":
	default:
		return skip("未读取到当前红包面板")
	}
	switch waitForActivityControl(ctx, minTime(expires, time.Now().Add(10*time.Second)), unavailable, func() bool {
		count, err := button.Count()
		return err == nil && count == 1
	}) {
	case roomVerificationStatus:
		return roomVerificationOutcome()
	case "visible":
	default:
		return skip("未找到当前红包的领取控件")
	}
	readyUntil := minTime(expires, time.Now().Add(10*time.Second))
	var participation redBagParticipation
	for {
		if !inLiveRoom() || !time.Now().Before(readyUntil) {
			return skip("未核对到可领取的同一红包")
		}
		if roomRequiresVerification(page) {
			return roomVerificationOutcome()
		}
		if detailsCurrent() && liveSubtype != "" && liveSubtype == room.RedBagSubType && locatorVisible(button) {
			current, err := readRedBagParticipation(panel, room.RedBagSubType, room.redBagPanelMaxRemaining)
			if err == errRedBagLikesPending || err == errRedBagPanelTooEarly || err == errRedBagPanelExpired {
				return skip(err.Error())
			}
			probeWindow := min(250*time.Millisecond, time.Until(readyUntil))
			if err == nil && probeWindow > 0 && button.Click(playwright.LocatorClickOptions{
				Trial: playwright.Bool(true), Timeout: playwright.Float(max(1, float64(probeWindow.Milliseconds()))),
			}) == nil {
				participation = current
				break
			}
		}
		if !waitLotteryTick(ctx, 150*time.Millisecond) {
			return skip("已停止等待红包")
		}
	}
	// Bind the exact frame only when the room, activity, and claim controls are ready.
	if count, err := iframe.Count(); err != nil || count != 1 {
		return skip("未识别出唯一红包面板")
	}
	currentElement, err := iframe.ElementHandle(playwright.LocatorElementHandleOptions{Timeout: playwright.Float(1000)})
	if err != nil || currentElement == nil {
		return skip("红包面板已更换")
	}
	defer currentElement.Dispose()
	frame, err := currentElement.ContentFrame()
	if err != nil || frame == nil {
		return skip("红包面板未加载")
	}
	var frameChanged atomic.Bool
	onFrameNavigate := func(changed playwright.Frame) {
		if changed == frame {
			frameChanged.Store(true)
		}
	}
	page.OnFrameNavigated(onFrameNavigate)
	defer page.RemoveListener("framenavigated", onFrameNavigate)
	inRoom := func() bool {
		return inLiveRoom() && !frame.IsDetached() && !frameChanged.Load()
	}
	panel = frame.Locator(redBagContentSelector)
	button = panel.Locator(claimSelector)
	countdown := panel.Locator(countdownSelector).Filter(playwright.LocatorFilterOptions{HasText: redBagCountdownDigit}).First()
	current, err := readRedBagParticipation(panel, room.RedBagSubType, room.redBagPanelMaxRemaining)
	if err != nil || current != participation || !inRoom() || !detailsCurrent() || liveSubtype != room.RedBagSubType || !locatorVisible(button) {
		return skip("领取前红包或面板已更换")
	}
	if locatorVisible(countdown) || readRedBagDraw(panel, nil).status != "" {
		return skip("红包面板已有倒计时或开奖提示")
	}
	assignedPanel, err := panel.ElementHandle(playwright.LocatorElementHandleOptions{Timeout: playwright.Float(1000)})
	if err != nil || assignedPanel == nil {
		return skip("未核对到唯一的红包面板")
	}
	defer assignedPanel.Dispose()
	samePanel := func() bool { return roomPanelStillCurrent(assignedPanel, redBagContentSelector) }
	if !samePanel() {
		return skip("红包面板已更换")
	}
	preparation := advance("prepared", browserTaskPreparation{spendDiamonds: participation.spendDiamonds, redBag: &participation})
	if preparation.Code != 200 {
		return skip(preparation.Message)
	}
	deadline := room.browserTaskDeadline(preparation)
	if inRoom() && roomRequiresVerification(page) {
		return roomVerificationOutcome()
	}
	if !inRoom() || !sameActivity() || !samePanel() || liveSubtype == "" || liveSubtype != room.RedBagSubType || !time.Now().Before(deadline(expires)) ||
		!locatorVisible(button) || locatorVisible(countdown) || readRedBagDraw(panel, nil).status != "" {
		return unconfirmed("领取前红包或面板已更换")
	}
	if current, err := readRedBagParticipation(panel, room.RedBagSubType, room.redBagPanelMaxRemaining); err != nil {
		return unconfirmed(err.Error())
	} else if current != participation {
		return unconfirmed(errRedBagCostUnconfirmed.Error())
	}
	var confirmGift string
	if participation.spendDiamonds == 1 {
		switch participation.subtype {
		case "heart_diamond":
			confirmGift = "送小心心"
		case "popular_gift":
			confirmGift = "送人气票"
		}
	}
	const visibleConfirm = ".root-button-area-right-container:visible"
	var dialog, confirmButton playwright.Locator
	if confirmGift != "" {
		dialog = panel.Locator("lynx-wrapper:has(" + visibleConfirm + ")")
		confirmButton = dialog.Locator(visibleConfirm)
		if count, err := confirmButton.Count(); err != nil || count != 0 {
			return unconfirmed("抢包前已有送礼确认控件")
		}
	}
	useFansClubPanel := false
	if participation.subtype == "fansclub_gift" && participation.spendDiamonds == 1 {
		count, err := page.Locator(redBagFansClubFrameSelector).Count()
		useFansClubPanel = err == nil && count == 0
	}
	_ = focusBrowserPage(page, false)
	if !inRoom() || !sameActivity() || liveSubtype != room.RedBagSubType || locatorVisible(countdown) ||
		!clickRedBagPanelControl(assignedPanel, claimSelector, deadline(expires), 2500*time.Millisecond) {
		return unconfirmed("红包领取控件未完成点击")
	}
	confirmationUnavailable := func() string {
		if !inRoom() || !sameActivity() || !samePanel() || liveSubtype != room.RedBagSubType || !time.Now().Before(deadline(expires)) {
			return "unavailable"
		}
		if roomRequiresVerification(page) {
			return roomVerificationStatus
		}
		return ""
	}
	checkAfterClick := func(delay time.Duration, checkBalance bool) lotteryBrowserResult {
		if !waitLotteryTick(ctx, min(delay, time.Until(deadline(expires)))) {
			return unconfirmed("抢包后未能核对当前红包")
		}
		switch confirmationUnavailable() {
		case roomVerificationStatus:
			return roomVerificationOutcome()
		case "unavailable":
			return unconfirmed("抢包后未能核对当前红包")
		}
		if checkBalance && !room.disableBalanceCheck && roomShowsInsufficientBalance(page) {
			return lotteryBrowserResult{status: lotteryInsufficientBalanceStatus}
		}
		return lotteryBrowserResult{}
	}
	if outcome := checkAfterClick(time.Second, participation.spendDiamonds == 1); outcome.status != "" {
		return outcome
	}
	paymentDeadline := minTime(expires, time.Now().Add(8*time.Second))
	paymentLookupUntil := paymentDeadline
	if confirmGift != "" {
		paymentLookupUntil = minTime(paymentDeadline, time.Now().Add(2*time.Second))
	}
	clubTaskAttempted, clubGiftSent := false, false
	for (confirmGift != "" || useFansClubPanel) && time.Now().Before(deadline(paymentLookupUntil)) && !locatorVisible(countdown) {
		switch confirmationUnavailable() {
		case roomVerificationStatus:
			return roomVerificationOutcome()
		case "unavailable":
			return unconfirmed("抢包后未能核对当前红包")
		}
		if confirmGift != "" && redBagGiftConfirmationMatches(dialog, confirmButton, confirmGift) {
			if confirmationUnavailable() == "" && !locatorVisible(countdown) &&
				clickRedBagPanelControl(assignedPanel, "lynx-wrapper "+visibleConfirm, deadline(paymentDeadline), 2*time.Second) {
				if outcome := checkAfterClick(2*time.Second, true); outcome.status != "" {
					return outcome
				}
			}
			break
		}
		if useFansClubPanel {
			switch {
			case !clubTaskAttempted:
				if gift := redBagFansClubGiftControl(page); gift != nil {
					clubTaskAttempted = true
					clubGiftSent = confirmationUnavailable() == "" && !locatorVisible(countdown) && clickActivityControl(gift, deadline(paymentDeadline), 5*time.Second, 0)
					if clubGiftSent {
						if outcome := checkAfterClick(2*time.Second, true); outcome.status != "" {
							return outcome
						}
					}
				}
			case clubGiftSent && locatorVisible(button):
				current, err := readRedBagParticipation(panel, room.RedBagSubType, room.redBagPanelMaxRemaining)
				if err == nil && current.spendDiamonds == 0 && current.subtype == participation.subtype && current.prizeCount == participation.prizeCount {
					if confirmationUnavailable() == "" && !locatorVisible(countdown) &&
						clickRedBagPanelControl(assignedPanel, claimSelector, deadline(paymentDeadline), 2*time.Second) {
						if outcome := checkAfterClick(time.Second, false); outcome.status != "" {
							return outcome
						}
					}
					useFansClubPanel = false
				}
			}
		}
		if !waitLotteryTick(ctx, 150*time.Millisecond) {
			break
		}
	}
	observation.watchDrawReplies()
	draw := roomDrawObservation{
		activity: observation, expires: expires, joinedPanel: assignedPanel, panelSelector: redBagContentSelector,
		matchResponse: func(reply playwright.Request) (bool, bool) {
			rows := browserRedBagRows(reply)
			matches, _ := matchBrowserRedBag(rows, room.RedBagID, room.EndTime, started.Unix())
			return matches, rows != nil && len(rows) == 0
		},
	}
	drawAvailable := func() bool { return inRoom() && samePanel() && draw.mayRead() }
	drawUntil := expires.Add(20 * time.Second)
	for _, ready := range []func() bool{
		func() bool {
			count, err := countdown.Count()
			return err == nil && count == 1
		},
		func() bool { return locatorVisible(countdown) },
	} {
		until := minTime(expires, time.Now().Add(3*time.Second))
		switch waitForActivityControl(ctx, deadline(until), confirmationUnavailable, ready) {
		case roomVerificationStatus:
			return roomVerificationOutcome()
		case "visible":
		default:
			// The original worker waits five seconds before reading the draw after a countdown timeout.
			// Without a participation marker the page result remains an unconfirmed observation.
			readAt := time.Now().Add(5 * time.Second)
			if drawAvailable() && !deadline(readAt).Before(readAt) &&
				waitLotteryTick(ctx, time.Until(readAt)) && drawAvailable() &&
				!time.Now().Before(expires) && time.Now().Before(deadline(drawUntil)) {
				if roomRequiresVerification(page) {
					return roomVerificationOutcome()
				}
				outcome := readRedBagDraw(panel, assignedPanel)
				if drawAvailable() {
					switch outcome.status {
					case "won":
						return unconfirmed("未看到抢包后的倒计时，当前红包面板显示中奖")
					case "lost":
						return unconfirmed("未看到抢包后的倒计时，当前红包面板显示未中奖")
					}
				}
			}
			return unconfirmed("未在当前红包看到抢包后的倒计时")
		}
	}
	if !inRoom() || !sameActivity() || !samePanel() || liveSubtype != room.RedBagSubType || !time.Now().Before(deadline(expires)) {
		return unconfirmed("确认参与时红包或面板已更换")
	}
	joinedAt := time.Now()
	// The original worker reads the result after the visible clock plus five seconds.
	clock, _ := countdown.TextContent(playwright.LocatorTextContentOptions{Timeout: playwright.Float(250)})
	drawDelay := min(redBagDrawDelaySeconds(clock), drawUntil.Sub(joinedAt).Seconds())
	readAt := joinedAt.Add(time.Duration(drawDelay * float64(time.Second)))
	if readAt.Before(expires) {
		readAt = expires
	}
	if result := advance("joined", browserTaskPreparation{joinedAt: joinedAt}); result.Code != 200 {
		return unconfirmed("本机未能保存红包参与确认")
	}
	for time.Now().Before(deadline(drawUntil)) && drawAvailable() {
		if roomRequiresVerification(page) {
			return roomVerificationOutcome()
		}
		if !time.Now().Before(readAt) {
			if outcome := readRedBagDraw(panel, assignedPanel); outcome.status != "" {
				if !drawAvailable() {
					break
				}
				return outcome
			}
		}
		if !waitLotteryTick(ctx, 250*time.Millisecond) {
			break
		}
	}
	return unconfirmed("未在当前红包面板确认开奖")
}

var redBagDrawClockPatterns = []*regexp.Regexp{
	regexp.MustCompile(`([0-9]+)[\s\p{Z}]*分[\s\p{Z}]*([0-9]+)[\s\p{Z}]*秒`),
	regexp.MustCompile(`([0-9]{1,2}):([0-9]{2})`),
	regexp.MustCompile(`([0-9]+)[\s\p{Z}]*秒`),
	regexp.MustCompile(`^[\s\p{Z}]*([0-9]+)[\s\p{Z}]*$`),
}

func redBagDrawDelaySeconds(clock string) float64 {
	for _, pattern := range redBagDrawClockPatterns {
		if parts := pattern.FindStringSubmatch(clock); parts != nil {
			value, _ := strconv.ParseFloat(parts[1], 64)
			if len(parts) == 3 {
				seconds, _ := strconv.ParseFloat(parts[2], 64)
				return value*60 + seconds + 5
			}
			return value + 5
		}
	}
	return 5
}

func clickRedBagPanelControl(panel playwright.ElementHandle, selector string, deadline time.Time, timeout time.Duration) bool {
	controls, err := panel.QuerySelectorAll(selector)
	for _, control := range controls {
		defer control.Dispose()
	}
	if err != nil || len(controls) != 1 || !roomPanelStillCurrent(panel, redBagContentSelector) {
		return false
	}
	remaining := min(time.Until(deadline), timeout)
	return remaining > 0 && controls[0].Click(playwright.ElementHandleClickOptions{Timeout: playwright.Float(max(1, float64(remaining.Milliseconds())))}) == nil
}

func locatorVisible(locator playwright.Locator) bool {
	visible, err := locator.IsVisible()
	return err == nil && visible
}

func redBagFansClubGiftControl(page playwright.Page) playwright.Locator {
	count, err := page.Locator(redBagFansClubFrameSelector).Count()
	if err != nil || count != 1 {
		return nil
	}
	frame := page.FrameLocator(redBagFansClubFrameSelector)
	if locatorVisible(frame.Locator(".fansclub-before .bottom-btn-text:visible").First()) {
		return nil
	}
	row := frame.Locator(".user-after-content .task-list > div:visible").Filter(playwright.LocatorFilterOptions{HasText: "送灯牌"})
	control := row.Locator(".item-right-btn-text:visible").Filter(playwright.LocatorFilterOptions{HasNotText: "已完成"})
	if !redBagGiftConfirmationMatches(row, control, "送灯牌") {
		return nil
	}
	return control
}

func redBagGiftConfirmationMatches(dialog, button playwright.Locator, gift string) bool {
	count, err := button.Count()
	if err != nil || count != 1 {
		return false
	}
	text, err := dialog.InnerText(playwright.LocatorInnerTextOptions{Timeout: playwright.Float(250)})
	if err != nil || strings.Contains(text, "红包已过期") {
		return false
	}
	for _, other := range []string{"送小心心", "送人气票", "送灯牌"} {
		if other != gift && strings.Contains(text, strings.TrimPrefix(other, "送")) {
			return false
		}
	}
	quotes := redBagDiamondCost.FindAllStringSubmatch(text, -1)
	if gift != "送灯牌" && strings.Contains(text, "需要支付") {
		return redBagPaymentConfirmation.MatchString(text) && (len(quotes) == 0 || redBagOneDiamondQuote(quotes))
	}
	return strings.Contains(text, gift) && redBagOneDiamondQuote(quotes)
}

func redBagOneDiamondQuote(quotes [][]string) bool {
	if len(quotes) == 0 {
		return false
	}
	for _, quote := range quotes {
		if quote[1] != "1" {
			return false
		}
	}
	return true
}

var (
	redBagDiamondCost             = regexp.MustCompile(`(?:花费|消耗)\s*([0-9]+)\s*钻(?:石)?`)
	redBagPaymentConfirmation     = regexp.MustCompile(`送出\s*1\s*个[\s\S]*?需要支付\s*1\s*钻[，,]\s*确定支付吗[？?]`)
	redBagCountdownDigit          = regexp.MustCompile(`[0-9]`)
	redBagRequiredLikes           = regexp.MustCompile(`点赞0*[1-9][0-9]*次抢红包`)
	redBagPanelSender             = regexp.MustCompile(`^【.*?】的`)
	redBagPanelPrizeCount         = regexp.MustCompile(`红包([0-9]+)`)
	redBagPanelPrizeValue         = regexp.MustCompile(`价值([0-9]+)`)
	redBagPanelCopiesCount        = regexp.MustCompile(`共([0-9]+)份`)
	redBagPanelMinuteClock        = regexp.MustCompile(`([0-9]+)分([0-9]+)秒`)
	redBagPanelSecondClock        = regexp.MustCompile(`([0-9]+)秒`)
	errRedBagLikesPending         = errors.New("当前红包仍要求点赞")
	errRedBagPanelTypeUnconfirmed = errors.New("面板未确认当前红包类型")
	errRedBagCostUnconfirmed      = errors.New("领取前未能确认当前红包的消耗条件")
	errRedBagPanelTooEarly        = errors.New("红包面板剩余时间超过模板上限")
	errRedBagPanelExpired         = errors.New("红包面板显示活动已过期")
)

type redBagParticipation struct {
	subtype       string
	spendDiamonds int64
	prizeCount    int64
	copiesCount   int64
}

func readRedBagPanelCount(parts []string) (int64, error) {
	if parts == nil {
		return 0, nil
	}
	return strconv.ParseInt(parts[1], 10, 64)
}

func redBagPanelRemainingSeconds(text string) float64 {
	if parts := redBagPanelMinuteClock.FindStringSubmatch(text); parts != nil {
		minutes, _ := strconv.ParseFloat(parts[1], 64)
		seconds, _ := strconv.ParseFloat(parts[2], 64)
		return minutes*60 + seconds
	}
	if parts := redBagPanelSecondClock.FindStringSubmatch(text); parts != nil {
		seconds, _ := strconv.ParseFloat(parts[1], 64)
		return seconds
	}
	return 0
}

func readRedBagParticipation(panel playwright.Locator, subtype string, maxRemaining *float64) (redBagParticipation, error) {
	parts, err := panel.Locator("raw-text:visible").AllTextContents()
	if err != nil {
		return redBagParticipation{}, errRedBagCostUnconfirmed
	}
	text := strings.TrimSpace(strings.Join(parts, ""))
	if halfway := len(text) / 2; len(text)%2 == 0 && text[:halfway] == text[halfway:] {
		text = text[:halfway]
	}
	text = strings.TrimSpace(redBagPanelSender.ReplaceAllString(text, ""))
	if strings.Contains(text, "红包已过期") {
		return redBagParticipation{}, errRedBagPanelExpired
	}
	if maxRemaining != nil && redBagPanelRemainingSeconds(text) > *maxRemaining {
		return redBagParticipation{}, errRedBagPanelTooEarly
	}
	if redBagRequiredLikes.MatchString(text) {
		return redBagParticipation{}, errRedBagLikesPending
	}
	if subtype == "like_diamond" || subtype == "common_diamond" || subtype == "common_gift" {
		if text == "" ||
			strings.Contains(text, "团粉红包") || strings.Contains(text, "人气红包") {
			return redBagParticipation{}, errRedBagPanelTypeUnconfirmed
		}
		subtype = "common_diamond"
		if strings.Contains(text, "红包价值") {
			subtype = "common_gift"
		}
	}
	participation := redBagParticipation{subtype: subtype}
	prizeText := redBagPanelPrizeValue.FindStringSubmatch(text)
	if prizeText == nil {
		prizeText = redBagPanelPrizeCount.FindStringSubmatch(text)
	}
	if participation.prizeCount, err = readRedBagPanelCount(prizeText); err != nil {
		return redBagParticipation{}, errRedBagCostUnconfirmed
	}
	if subtype != "popular_gift" && subtype != "fansclub_gift" {
		if participation.copiesCount, err = readRedBagPanelCount(redBagPanelCopiesCount.FindStringSubmatch(text)); err != nil {
			return redBagParticipation{}, errRedBagCostUnconfirmed
		}
	}
	quotes := redBagDiamondCost.FindAllStringSubmatch(text, -1)
	const ticketAlreadySent = "本小时已送人气票"
	var required, already string
	switch subtype {
	case "heart_diamond":
		required = "送小心心"
	case "popular_gift":
		required, already = "送人气票", ticketAlreadySent
	case "fansclub_gift":
		required, already = "送灯牌", "今日已送过灯牌"
	}
	conditions := text
	if already != "" {
		conditions = strings.ReplaceAll(conditions, already, "")
	} else if required == "" {
		conditions = strings.ReplaceAll(conditions, ticketAlreadySent, "")
	}
	for _, gift := range []string{"送小心心", "送人气票", "送灯牌"} {
		if gift != required && strings.Contains(conditions, gift) {
			return redBagParticipation{}, errRedBagCostUnconfirmed
		}
	}
	if required == "" {
		if len(quotes) == 0 {
			return participation, nil
		}
		return redBagParticipation{}, errRedBagCostUnconfirmed
	}
	needsGift := strings.Contains(conditions, required)
	if subtype == "fansclub_gift" && strings.Contains(text, already) && !needsGift && len(quotes) == 0 {
		return participation, nil
	}
	if !needsGift || !redBagOneDiamondQuote(quotes) {
		return redBagParticipation{}, errRedBagCostUnconfirmed
	}
	participation.spendDiamonds = 1
	return participation, nil
}

func matchBrowserRedBag(rows []json.RawMessage, id string, end, since int64) (bool, string) {
	matched := false
	var subtype string
	for _, row := range rows {
		var bag browserRedBag
		if json.Unmarshal(row, &bag) != nil {
			return false, ""
		}
		if _, err := bag.prizeCount(); err != nil {
			return false, ""
		}
		if draw := bag.drawTime(); draw >= since {
			if string(bag.ID) != id || draw != end {
				return false, ""
			}
			_, kind, _, _ := bag.classification()
			if !matched {
				subtype = kind
			} else if subtype != kind {
				subtype = ""
			}
			matched = true
		}
	}
	return matched, subtype
}

const (
	redBagReceiptSpacing = `[\s\p{Z}]*`
	redBagAwardPrefix    = `获得` + redBagReceiptSpacing
	redBagAwardUnit      = redBagReceiptSpacing + `钻(?:石)?`
	redBagAwardText      = redBagAwardPrefix + `[0-9]+` + redBagAwardUnit
	redBagCreditText     = `([0-9]+)` + redBagReceiptSpacing + `钻` + redBagReceiptSpacing + `已放入[账帐]户`
)

var redBagDiamondReceipt = regexp.MustCompile(`^` + redBagAwardPrefix + `([0-9]+)` + redBagAwardUnit + `$`)
var redBagAccountReceipt = regexp.MustCompile(`^(?:` + redBagAwardText + redBagReceiptSpacing + `|` + redBagAwardPrefix +
	`)?` + redBagCreditText + `(?:` + redBagReceiptSpacing + redBagAwardText + `)?$`)
var redBagGiftReceipt = regexp.MustCompile(`^已抢到(?:([0-9]+)个)?([^奖励\n]+?)奖励已放入礼物背包$`)

func readRedBagDraw(panel playwright.Locator, joinedPanel playwright.ElementHandle) lotteryBrowserResult {
	const selector = "raw-text:visible"
	var lines []string
	var err error
	if joinedPanel != nil {
		var nodes []playwright.ElementHandle
		nodes, err = joinedPanel.QuerySelectorAll(selector)
		for _, node := range nodes {
			defer node.Dispose()
		}
		for _, node := range nodes {
			text, readErr := node.TextContent()
			if readErr != nil {
				return lotteryBrowserResult{}
			}
			lines = append(lines, text)
		}
	} else {
		lines, err = panel.Locator(selector).AllTextContents()
	}
	if err != nil {
		return lotteryBrowserResult{}
	}
	for i := range lines {
		lines[i] = strings.TrimSpace(lines[i])
	}
	text := strings.Join(lines, "")
	if halfway := len(text) / 2; len(text)%2 == 0 && text[:halfway] == text[halfway:] {
		text = text[:halfway]
	}
	return parseRedBagDrawText(text)
}

func parseRedBagDrawText(text string) lotteryBrowserResult {
	// The terminal text can include captions from the same red packet panel.
	text = strings.TrimSpace(text)
	for _, title := range []string{"钻石红包", "礼物红包"} {
		text = strings.TrimSpace(strings.TrimPrefix(text, title))
	}
	for _, caption := range []string{"查看礼物", "直播间红包"} {
		text = strings.TrimSpace(strings.TrimSuffix(text, caption))
	}
	if text == "未中奖" || text == "感谢参与未中奖" {
		return lotteryBrowserResult{status: "lost"}
	}
	text = strings.TrimSpace(strings.TrimPrefix(text, "恭喜中奖"))
	// The original uses the explicit account credit when both diamond messages are present.
	match := redBagAccountReceipt.FindStringSubmatch(text)
	if match == nil {
		match = redBagDiamondReceipt.FindStringSubmatch(text)
	}
	if match != nil {
		if number, err := strconv.ParseInt(match[1], 10, 64); err == nil && number > 0 && number <= 1_000_000_000 {
			return lotteryBrowserResult{status: "won", prize: &lotteryBrowserPrize{Kind: "diamond", Quantity: number}}
		}
	}
	if match := redBagGiftReceipt.FindStringSubmatch(text); match != nil {
		name := strings.TrimSpace(match[2])
		quantity := int64(1)
		if match[1] != "" {
			var err error
			quantity, err = strconv.ParseInt(match[1], 10, 64)
			if err != nil || quantity <= 0 || quantity > 1_000_000_000 {
				return lotteryBrowserResult{}
			}
		}
		if name != "" && len([]rune(name)) <= 160 && !strings.ContainsRune(name, 0) {
			if name == "钻石" {
				return lotteryBrowserResult{status: "won", prize: &lotteryBrowserPrize{Kind: "diamond", Quantity: quantity}}
			}
			return lotteryBrowserResult{status: "won", prize: &lotteryBrowserPrize{Kind: "gift", Name: name, Quantity: quantity}}
		}
	}
	return lotteryBrowserResult{}
}
