package main

import (
	"bytes"
	"context"
	"encoding/json"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode/utf8"

	"github.com/mxschmitt/playwright-go"
)

type roomActivityPanel struct {
	Kind         string `json:"kind"`
	Status       string `json:"status"`
	ActivityID   string `json:"activityId,omitempty"`
	Participated bool   `json:"participated,omitempty"`
	lotteryPanelStats
}

const lotteryPanelSelector = "#lottery_close_cotainer"
const redBagContentSelector = ".scale_container"
const roomVerificationStatus = "verification"
const activityIconClickFailed = "activityIconClickFailed"
const activityPanelOpenFailed = "activityPanelOpenFailed"

const earlyLiveOptimizationScript = `(() => {
	if (window.__zhisuanEarlyLiveOptInstalled) return;
	window.__zhisuanEarlyLiveOptInstalled = true;
	const proto = window.HTMLMediaElement && window.HTMLMediaElement.prototype;
	if (proto && !proto.__zhisuanOrigPlay) {
		proto.__zhisuanOrigPlay = proto.play;
		proto.play = function () {
			if (window.__zhisuanAutoPauseLive) {
				try { this.muted = true; if (!this.paused) this.pause(); } catch {}
				return Promise.resolve();
			}
			return proto.__zhisuanOrigPlay.apply(this, arguments);
		};
	}
	const applyStyle = () => {
		if (!window.__zhisuanAutoPauseLive || document.getElementById('__zhisuan-live-opt-style')) return;
		const style = document.createElement('style');
		style.id = '__zhisuan-live-opt-style';
		style.textContent = 'div[data-e2e="hour-rank-entrance"],.Le05kxO_.WDEuOF0B,#GiftTrayLayout,#BottomLayout,#TipsLayout,.danmaku-container,xg-danmu,[data-e2e="danmaku"]{display:none!important;visibility:hidden!important;}';
		(document.head || document.documentElement)?.appendChild(style);
	};
	if (document.readyState === 'loading') {
		document.addEventListener('DOMContentLoaded', applyStyle, { once: true });
	} else {
		applyStyle();
	}
})();`

func installEarlyTaskVideoOptimization(page playwright.Page, pause bool) {
	if page == nil {
		return
	}
	flag := "window.__zhisuanAutoPauseLive = false;"
	if pause {
		flag = "window.__zhisuanAutoPauseLive = true;\n" + earlyLiveOptimizationScript
	}
	_ = page.AddInitScript(playwright.Script{Content: playwright.String(flag)})
}

func configureTaskVideoPlayback(page playwright.Page, destination string, pause bool) {
	if current, valid := officialLiveURL(page.URL()); !valid || current != destination {
		return
	}
	_, _ = page.Evaluate(`pause => {
		const timerKey = '__zhisuanLocalPauseVideoTimer';
		const playbackKey = '__zhisuanLocalPausedPlayback';
		const canvasKey = '__zhisuanLocalPausedCanvases';
		const playback = window[playbackKey] ?? new Map();
		const canvases = window[canvasKey] ?? new Map();
		window.__zhisuanAutoPauseLive = pause === true;
		const restoreVideo = (video, original) => {
			try {
				video.play = original.play;
				video.muted = original.muted;
			} catch {}
			playback.delete(video);
		};
		const restoreCanvas = (canvas, original) => {
			try {
				canvas.width = original.width;
				canvas.height = original.height;
			} catch {}
			try {
				canvas.style.display = original.display;
			} catch {}
			canvases.delete(canvas);
		};
		const tuneCanvases = compress => {
			for (const [canvas, original] of canvases) {
				if (!document.contains(canvas)) restoreCanvas(canvas, original);
			}
			for (const canvas of document.querySelectorAll('canvas')) {
				if (compress) {
					if (!canvases.has(canvas)) {
						canvases.set(canvas, { width: canvas.width, height: canvas.height, display: canvas.style.display });
						try {
							canvas.width = 1;
							canvas.height = 1;
						} catch {}
					}
					try {
						canvas.style.display = 'none';
					} catch {}
				} else if (canvases.has(canvas)) {
					restoreCanvas(canvas, canvases.get(canvas));
				}
			}
		};
		if (!pause) {
			if (window[timerKey] !== undefined) clearInterval(window[timerKey]);
			delete window[timerKey];
			for (const [video, original] of playback) {
				restoreVideo(video, original);
			}
			delete window[playbackKey];
			for (const [canvas, original] of canvases) {
				restoreCanvas(canvas, original);
			}
			delete window[canvasKey];
			document.getElementById('__zhisuan-live-opt-style')?.remove();
			return;
		}
		window[playbackKey] = playback;
		window[canvasKey] = canvases;
		const simplifyRoom = () => {
			try {
				const qualitySelectorDom = document.querySelector('div[data-e2e="quality-selector"]');
				if (qualitySelectorDom && qualitySelectorDom.lastChild && qualitySelectorDom.lastChild.firstChild) {
					if (!qualitySelectorDom.lastChild.firstChild.style.background) {
						qualitySelectorDom.lastChild.click();
					}
				}
				for (const element of document.querySelectorAll('div[data-e2e="hour-rank-entrance"], .Le05kxO_.WDEuOF0B, #GiftTrayLayout, #BottomLayout, #TipsLayout')) {
					element.remove();
				}
				for (const closeComments of document.querySelectorAll('.KH9DQgyz, .chatroom_close')) {
					closeComments.click();
				}
			} catch {}
			for (const [video, original] of playback) {
				if (!document.contains(video)) restoreVideo(video, original);
			}
			for (const video of document.querySelectorAll('video')) {
				try {
					if (!playback.has(video)) {
						playback.set(video, { play: video.play, muted: video.muted });
						video.play = () => Promise.resolve();
					}
					video.muted = true;
					if (!video.paused) video.pause();
				} catch {}
			}
			tuneCanvases(true);
		};
		simplifyRoom();
		if (window[timerKey] === undefined) window[timerKey] = setInterval(simplifyRoom, 1000);
	}`, pause)
}

func roomRequiresVerification(page playwright.Page) bool {
	count, err := page.Locator(`iframe[src^="https://rmc.bytedance.com/verifycenter/captcha/v2"]`).Count()
	return err == nil && count > 0
}

type lotteryPanelStats struct {
	CountdownSeconds *int   `json:"countdownSeconds,omitempty"`
	Participants     *int64 `json:"participants,omitempty"`
	BagCount         *int64 `json:"bagCount,omitempty"`
}

const lotteryDetailsPath = "/webcast/lottery/melon/lottery_info/"

type lotteryRoomObservation struct {
	mu          sync.Mutex
	request     playwright.Request
	onFinished  func(playwright.Request)
	watching    bool
	drawReplies []playwright.Request
	missedReply bool
}

func observeLotteryRoom(page playwright.Page, roomID string) *lotteryRoomObservation {
	return observeRoomActivity(page, roomID, lotteryDetailsPath)
}

func observeRoomActivity(page playwright.Page, roomID, detailPath string) *lotteryRoomObservation {
	observed := &lotteryRoomObservation{}
	frame := page.MainFrame()
	started := float64(time.Now().UnixMilli())
	observed.onFinished = func(request playwright.Request) {
		target := liveRoomResponseURL(request, frame, started)
		if target == nil || target.Path != detailPath {
			return
		}
		values := target.Query()["room_id"]
		if len(values) != 1 || values[0] != roomID {
			return
		}
		observed.mu.Lock()
		if observed.request == nil || observed.request.Timing().StartTime <= request.Timing().StartTime {
			observed.request = request
		}
		if observed.watching {
			if len(observed.drawReplies) < 32 {
				observed.drawReplies = append(observed.drawReplies, request)
			} else {
				observed.missedReply = true
			}
		}
		observed.mu.Unlock()
	}
	page.OnRequestFinished(observed.onFinished)
	return observed
}

func (observed *lotteryRoomObservation) latestRequest() playwright.Request {
	observed.mu.Lock()
	defer observed.mu.Unlock()
	return observed.request
}

func (observed *lotteryRoomObservation) watchDrawReplies() {
	observed.mu.Lock()
	defer observed.mu.Unlock()
	observed.watching = true
	if observed.request != nil {
		observed.drawReplies = append(observed.drawReplies, observed.request)
	}
}

func (observed *lotteryRoomObservation) takeDrawReplies() ([]playwright.Request, bool) {
	observed.mu.Lock()
	defer observed.mu.Unlock()
	replies := observed.drawReplies
	observed.drawReplies = nil
	return replies, !observed.missedReply
}

type roomDrawObservation struct {
	activity         *lotteryRoomObservation
	expires          time.Time
	matchResponse    func(playwright.Request) (matches, empty bool)
	joinedPanel      playwright.ElementHandle
	panelSelector    string
	cleared, invalid bool
}

func (draw *roomDrawObservation) mayRead() bool {
	if draw.invalid {
		return false
	}
	replies, complete := draw.activity.takeDrawReplies()
	if !complete {
		return false
	}
	for _, reply := range replies {
		matches, empty := draw.matchResponse(reply)
		if matches {
			continue
		}
		if !empty || reply.Timing().StartTime < float64(draw.expires.UnixMilli()) {
			draw.invalid = true
			return false
		}
		draw.cleared = true
	}
	if !draw.cleared {
		return true
	}
	// A cleared detail after the draw leaves only the original joined panel as evidence.
	draw.invalid = !roomPanelStillCurrent(draw.joinedPanel, draw.panelSelector)
	return !draw.invalid
}

func roomPanelStillCurrent(panel playwright.ElementHandle, selector string) bool {
	if panel == nil {
		return false
	}
	current, err := panel.Evaluate(`(node, selector) => node.isConnected && node === node.getRootNode().querySelector(selector)`, selector)
	return err == nil && current == true
}

func confirmedRoomPanel(frame playwright.Frame, panelSelector, markerSelector string) playwright.ElementHandle {
	panel, err := frame.QuerySelector(panelSelector)
	if err != nil || panel == nil {
		return nil
	}
	if marker, err := panel.QuerySelector(markerSelector); err == nil && marker != nil {
		visible, _ := marker.IsVisible()
		_ = marker.Dispose()
		if visible {
			return panel
		}
	}
	_ = panel.Dispose()
	return nil
}

func liveRoomResponseURL(request playwright.Request, frame playwright.Frame, started float64) *url.URL {
	if request.Method() != "GET" || (request.ResourceType() != "xhr" && request.ResourceType() != "fetch") ||
		request.Frame() != frame || request.Timing().StartTime < started || request.RedirectedFrom() != nil {
		return nil
	}
	target, err := url.Parse(request.URL())
	if err != nil || target.Scheme != "https" || target.Host != "live.douyin.com" || target.User != nil {
		return nil
	}
	return target
}

func readBrowserResponse(request playwright.Request, output any) bool {
	if request == nil {
		return false
	}
	response, err := request.ExistingResponse()
	if err != nil || response == nil || response.Status() != 200 || response.FromServiceWorker() {
		return false
	}
	body, err := response.Body()
	return err == nil && json.Unmarshal(body, output) == nil
}

type browserLottery struct {
	ID             string          `json:"-"`
	StartTime      json.RawMessage `json:"start_time"`
	DrawTime       int64           `json:"-"`
	LuckyCount     json.RawMessage `json:"lucky_count"`
	CandidateCount json.RawMessage `json:"candidate_num"`
	PrizeCount     json.RawMessage `json:"prize_count"`
	PrizeInfo      json.RawMessage `json:"prize_info"`
	Conditions     json.RawMessage `json:"conditions"`
}

const (
	browserFreeLotteryType     = 3
	browserFansClubLotteryType = 8
)

func browserLotteryType(raw json.RawMessage) int {
	var conditions []*struct {
		Type float64 `json:"type"`
	}
	if json.Unmarshal(raw, &conditions) != nil {
		return 0
	}
	seen := make(map[float64]bool, 4)
	for _, condition := range conditions {
		if condition == nil {
			continue
		}
		switch condition.Type {
		case 3, 6, 7, 8:
			seen[condition.Type] = true
		default:
			return 0
		}
	}
	if len(seen) == 0 {
		return 0
	}
	if len(seen) == 2 && seen[3] && seen[6] {
		return browserFreeLotteryType
	}
	return browserFansClubLotteryType
}

func readBrowserLottery(request playwright.Request) *browserLottery {
	info := readBrowserLotteryResponse(request)
	if info == nil || info.DrawTime <= time.Now().Unix() {
		return nil
	}
	return info
}

func readBrowserLotteryResponse(request playwright.Request) *browserLottery {
	info, _ := readBrowserLotterySnapshot(request)
	return info
}

func readBrowserLotterySnapshot(request playwright.Request) (*browserLottery, bool) {
	var reply struct {
		StatusCode *int `json:"status_code"`
		Data       struct {
			LotteryInfo json.RawMessage `json:"lottery_info"`
		} `json:"data"`
	}
	if !readBrowserResponse(request, &reply) || reply.StatusCode == nil || *reply.StatusCode != 0 {
		return nil, false
	}
	if bytes.Equal(reply.Data.LotteryInfo, []byte("null")) {
		return nil, true
	}
	return decodeBrowserLottery(reply.Data.LotteryInfo), false
}

func decodeBrowserLottery(raw json.RawMessage) *browserLottery {
	var wire struct {
		browserLottery
		ActivityID  json.RawMessage `json:"lottery_id_str"`
		DrawSeconds json.Number     `json:"draw_time"`
	}
	if json.Unmarshal(raw, &wire) != nil {
		return nil
	}
	var id string
	if json.Unmarshal(wire.ActivityID, &id) != nil {
		// A numeric activity identifier must retain its decimal digits for same-activity checks.
		id = string(wire.ActivityID)
		if id == "0" || !liveRoomID.MatchString(id) {
			return nil
		}
	}
	// Keep legacy string identifiers within the local intake's text limits.
	if id == "" || strings.TrimSpace(id) != id || utf8.RuneCountInString(id) > 120 || strings.ContainsRune(id, 0) {
		return nil
	}
	seconds, err := wire.DrawSeconds.Int64()
	if err != nil || seconds <= 0 {
		return nil
	}
	wire.browserLottery.ID = id
	wire.browserLottery.DrawTime = seconds
	return &wire.browserLottery
}

var lotteryClockLine = regexp.MustCompile(`^([0-9]{1,2}):([0-9]{2})$`)
var lotteryCountText = regexp.MustCompile(`(?m)^([0-9]+)[\s\p{Z}\v\x{FEFF}]*(人已参加|个福袋)$`)

func readLotteryPanelStats(body string) lotteryPanelStats {
	var stats lotteryPanelStats
	lines := strings.Split(body, "\n")
	for i, raw := range lines {
		line := strings.TrimSpace(raw)
		lines[i] = line
		if match := lotteryClockLine.FindStringSubmatch(line); match != nil && stats.CountdownSeconds == nil {
			minutes, _ := strconv.Atoi(match[1])
			seconds, _ := strconv.Atoi(match[2])
			if seconds < 60 {
				total := minutes*60 + seconds
				stats.CountdownSeconds = &total
			}
		}
	}
	for _, match := range lotteryCountText.FindAllStringSubmatch(strings.Join(lines, "\n"), -1) {
		count, err := strconv.ParseInt(match[1], 10, 64)
		if err != nil {
			continue
		}
		switch {
		case match[2] == "人已参加" && stats.Participants == nil:
			stats.Participants = &count
		case match[2] == "个福袋" && stats.BagCount == nil:
			stats.BagCount = &count
		}
	}
	return stats
}

func roomUnavailableReason(page playwright.Page, destination string, expires time.Time) string {
	if page.IsClosed() {
		return "unavailable"
	}
	current, valid := officialLiveURL(page.URL())
	if !valid || current != destination {
		return "roomChanged"
	}
	if !time.Now().Before(expires) {
		return "expired"
	}
	if roomRequiresVerification(page) {
		return roomVerificationStatus
	}
	return ""
}

func openRoomActivityPanel(page playwright.Page, destination, kind string, expires time.Time) roomActivityPanel {
	return openRoomActivityPanelWithin(page, destination, kind, expires, 2500*time.Millisecond)
}

func activityPanelSelectors(kind string) (icon, panel string) {
	if kind == "redBag" {
		return redBagIconSelector, redBagFrameSelector
	}
	return ".dVxrjT_h", lotteryPanelSelector
}

func waitForActivityControl(ctx context.Context, deadline time.Time, unavailable func() string, ready func() bool) string {
	for ctx.Err() == nil {
		if status := unavailable(); status != "" {
			return status
		}
		if !time.Now().Before(deadline) {
			break
		}
		if ready() {
			return "visible"
		}
		if !waitLotteryTick(ctx, min(150*time.Millisecond, time.Until(deadline))) {
			break
		}
	}
	return "unavailable"
}

func clickActivityControl(control playwright.Locator, deadline time.Time, timeout, delay time.Duration) bool {
	remaining := min(time.Until(deadline), timeout)
	return remaining > 0 && control.Click(playwright.LocatorClickOptions{
		Timeout: playwright.Float(max(1, float64(remaining.Milliseconds()))),
		Delay:   playwright.Float(float64(delay.Milliseconds())),
	}) == nil
}

func openTaskActivityPanel(ctx context.Context, page playwright.Page, destination, kind string, expires time.Time, iconWaitSeconds int64) string {
	const maxDurationSeconds = int64((1<<63 - 1) / time.Second)
	if iconWaitSeconds <= 0 {
		iconWaitSeconds = 10
	}
	iconWait := time.Duration(min(iconWaitSeconds, maxDurationSeconds)) * time.Second
	iconSelector, panelSelector := activityPanelSelectors(kind)
	icon, shell := page.Locator(iconSelector), page.Locator(panelSelector)
	panelVisible := func() bool { return locatorVisible(shell) }
	if kind == "redBag" {
		content := page.FrameLocator(panelSelector).Locator(redBagContentSelector)
		panelVisible = func() bool { return locatorVisible(shell) && locatorVisible(content) }
	}
	unavailable := func() string { return roomUnavailableReason(page, destination, expires) }
	for attempt := range 3 {
		if kind != "redBag" || attempt != 0 || !locatorVisible(shell) {
			if kind == "redBag" {
				findDeadline := minTime(expires, time.Now().Add(iconWait))
				if status := waitForActivityControl(ctx, findDeadline, unavailable, func() bool {
					if panelVisible() {
						return true
					}
					count, err := icon.Count()
					return err == nil && count == 1 && locatorVisible(icon)
				}); status != "visible" {
					return status
				}
			}
			if panelVisible() {
				return "visible"
			}
			if status := unavailable(); status != "" {
				return status
			}
			if ctx.Err() != nil {
				return "unavailable"
			}
			var clickDelay time.Duration
			if kind == "lottery" {
				clickDelay = 200 * time.Millisecond
			}
			if !clickActivityControl(icon, expires, iconWait, clickDelay) {
				if ctx.Err() == nil {
					if status := unavailable(); status != "" {
						return status
					}
					return activityIconClickFailed
				}
				return "unavailable"
			}
		}
		if status := waitForActivityControl(ctx, minTime(expires, time.Now().Add(5*time.Second)), unavailable, panelVisible); status != "unavailable" {
			return status
		}
		if attempt == 2 {
			if ctx.Err() == nil && unavailable() == "" {
				return activityPanelOpenFailed
			}
			break
		}
		if !waitLotteryTick(ctx, min(2*time.Second, time.Until(expires))) {
			break
		}
	}
	return "unavailable"
}

func openRoomActivityPanelWithin(page playwright.Page, destination, kind string, expires time.Time, iconWait time.Duration) (result roomActivityPanel) {
	result.Kind, result.Status = kind, "unavailable"
	if reason := roomUnavailableReason(page, destination, expires); reason != "" {
		result.Status = reason
		return result
	}
	defer func() {
		if reason := roomUnavailableReason(page, destination, expires); reason != "" {
			result = roomActivityPanel{Kind: kind, Status: reason}
		}
	}()
	iconSelector, panelSelector := activityPanelSelectors(kind)
	panel := page.Locator(panelSelector)
	visible, err := panel.IsVisible()
	if err != nil {
		return result
	}
	if !visible {
		icon := page.Locator(iconSelector)
		now := time.Now()
		deadline := now.Add(min(expires.Sub(now), iconWait))
		if err := icon.WaitFor(playwright.LocatorWaitForOptions{
			State:   playwright.WaitForSelectorStateVisible,
			Timeout: playwright.Float(max(1, time.Until(deadline).Seconds()*1000)),
		}); err != nil {
			return result
		}
		if reason := roomUnavailableReason(page, destination, expires); reason != "" {
			result.Status = reason
			return result
		}
		clickRemaining := time.Until(deadline)
		if clickRemaining <= 0 {
			return result
		}
		if err := icon.Click(playwright.LocatorClickOptions{
			Timeout: playwright.Float(max(1, clickRemaining.Seconds()*1000)),
		}); err != nil {
			return result
		}
		remaining := time.Until(expires)
		if remaining <= 0 {
			result.Status = "expired"
			return result
		}
		if err := panel.WaitFor(playwright.LocatorWaitForOptions{
			State:   playwright.WaitForSelectorStateVisible,
			Timeout: playwright.Float(max(1, min(remaining.Seconds()*1000, 2000))),
		}); err != nil {
			return result
		}
	}
	return readOpenRoomActivityPanel(page, kind, expires)
}

func readOpenRoomActivityPanel(page playwright.Page, kind string, expires time.Time) (result roomActivityPanel) {
	result.Kind, result.Status = kind, "unavailable"
	remaining := time.Until(expires)
	if remaining <= 0 {
		result.Status = "expired"
		return result
	}
	timeout := playwright.Float(max(1, min(remaining.Seconds()*1000, 1000)))
	_, panelSelector := activityPanelSelectors(kind)
	if kind == "redBag" {
		content := page.FrameLocator(panelSelector).Locator(redBagContentSelector).First()
		if err := content.WaitFor(playwright.LocatorWaitForOptions{
			State: playwright.WaitForSelectorStateVisible, Timeout: timeout,
		}); err == nil {
			result.Status = "visible"
		}
		return result
	}
	panel := page.Locator(panelSelector)
	body, err := panel.InnerText(playwright.LocatorInnerTextOptions{Timeout: timeout})
	if err == nil {
		result.lotteryPanelStats = readLotteryPanelStats(body)
	}
	comment, _ := panel.GetByText("一键发评论参与福袋", playwright.LocatorGetByTextOptions{Exact: playwright.Bool(true)}).IsVisible()
	switch {
	case result.CountdownSeconds != nil && *result.CountdownSeconds == 0:
		result.Status = "expired"
	case comment:
		result.Status = "commentRequired"
	case result.CountdownSeconds == nil:
		result.Status = "detailsUnavailable"
	default:
		result.Status = "visible"
	}
	return result
}
