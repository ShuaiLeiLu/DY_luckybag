package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/mxschmitt/playwright-go"
)

func TestParseLotteryJoinPlatformReceipt(t *testing.T) {
	requestURL := "https://live.douyin.com/webcast/lottery/melon/update_user_condition/?aid=6383"
	body := []byte(`{"data":{},"extra":{"now":1796088824135},"status_code":0}`)
	hash, ok := parseLotteryJoinPlatformReceipt(
		requestURL,
		"POST",
		"condition_type=6&lottery_id=7714140156407646986",
		body,
		"7714140156407646986",
	)
	digest := sha256.Sum256(body)
	if !ok || hash != hex.EncodeToString(digest[:]) {
		t.Fatalf("valid join receipt = %q, %t", hash, ok)
	}
	for _, test := range []struct {
		name    string
		url     string
		method  string
		body    string
		payload []byte
	}{
		{name: "wrong condition", url: requestURL, method: "POST", body: "condition_type=3&lottery_id=7714140156407646986", payload: body},
		{name: "wrong activity", url: requestURL, method: "POST", body: "condition_type=6&lottery_id=7714140156407646987", payload: body},
		{name: "wrong method", url: requestURL, method: "GET", body: "condition_type=6&lottery_id=7714140156407646986", payload: body},
		{name: "business failure", url: requestURL, method: "POST", body: "condition_type=6&lottery_id=7714140156407646986", payload: []byte(`{"status_code":10001}`)},
	} {
		t.Run(test.name, func(t *testing.T) {
			if _, ok := parseLotteryJoinPlatformReceipt(test.url, test.method, test.body, test.payload, "7714140156407646986"); ok {
				t.Fatal("invalid join receipt accepted")
			}
		})
	}
}

func TestParseLotteryDrawPlatformReceipt(t *testing.T) {
	requestURL := "https://live.douyin.com/webcast/lottery/melon/check_user_right/?lottery_id=7714140156407646986&room_id=7714120635794230042"
	body := []byte(`{"data":{"lottery_info":{"lottery_id":7714140156407646986,"room_id":7714120635794230042,"room_id_str":"7714120635794230042","draw_time":1796088999,"real_draw_time":1796088997}},"extra":{"now":1796088998395},"status_code":0}`)
	result, ok := parseLotteryDrawPlatformReceipt(requestURL, "GET", body, "7714120635794230042", "7714140156407646986", 1796088999)
	digest := sha256.Sum256(body)
	if !ok || result.status != "lost" || result.receiptSource != "platform" || result.platformReceiptHash != hex.EncodeToString(digest[:]) {
		t.Fatalf("valid draw receipt = %+v, %t", result, ok)
	}
	for _, test := range []struct {
		name     string
		url      string
		body     []byte
		drawTime int64
	}{
		{name: "wrong deadline", url: requestURL, body: body, drawTime: 1796088998},
		{name: "wrong room in response", url: requestURL, body: []byte(`{"data":{"lottery_info":{"lottery_id":7714140156407646986,"room_id":7714120635794230043,"draw_time":1796088999,"real_draw_time":1796088997}},"extra":{"now":1796088998395},"status_code":0}`), drawTime: 1796088999},
		{name: "not drawn", url: requestURL, body: []byte(`{"data":{"lottery_info":{"lottery_id":7714140156407646986,"draw_time":1796088999,"real_draw_time":0}},"extra":{"now":1796088900000},"status_code":0}`), drawTime: 1796088999},
		{name: "future result", url: requestURL, body: []byte(`{"data":{"lottery_info":{"lottery_id":7714140156407646986,"draw_time":1796088999,"real_draw_time":1796088997}},"extra":{"now":1796088990000},"status_code":0}`), drawTime: 1796088999},
		{name: "business failure", url: requestURL, body: []byte(`{"status_code":10001}`), drawTime: 1796088999},
	} {
		t.Run(test.name, func(t *testing.T) {
			if _, ok := parseLotteryDrawPlatformReceipt(test.url, "GET", test.body, "7714120635794230042", "7714140156407646986", test.drawTime); ok {
				t.Fatal("invalid draw receipt accepted")
			}
		})
	}
}

func TestPlatformDrawPrizeFollowsOriginalHandler(t *testing.T) {
	const drawURL = liveHome + "webcast/lottery/melon/check_user_right/?lottery_id=34567&room_id=23456"
	for _, test := range []struct {
		name, lucky, prizeInfo, status string
		prize                          *lotteryBrowserPrize
	}{
		{"no prize", `null`, `null`, "lost", nil},
		{"diamond", `{"prize_type":1,"grant_count":7}`, `null`, "won", &lotteryBrowserPrize{Kind: "diamond", Quantity: 7}},
		{"string diamond count", `{"prize_type":1,"grant_count":"7"}`, `null`, "won", &lotteryBrowserPrize{Kind: "diamond", Quantity: 7}},
		{"missing diamond count", `{"prize_type":1}`, `null`, "won", &lotteryBrowserPrize{Kind: "diamond"}},
		{"two physical awards", `{"prize_type":2,"grant_count":2}`, `{"name":"fixture item"}`, "won", &lotteryBrowserPrize{Kind: "item", Name: "fixture item", Quantity: 2}},
		{"missing physical details", `{"prize_type":2,"grant_count":2}`, `null`, "unconfirmed", nil},
		{"unknown type", `{"prize_type":"1","grant_count":7}`, `null`, "won", nil},
	} {
		t.Run(test.name, func(t *testing.T) {
			body := []byte(fmt.Sprintf(`{"status_code":0,"extra":{"now":100000},"data":{"lottery_info":{"lottery_id":34567,"room_id":23456,"draw_time":100,"real_draw_time":100,"prize_info":%s},"user_lucky_info":%s}}`, test.prizeInfo, test.lucky))
			got, ok := parseLotteryDrawPlatformReceipt(drawURL, "GET", body, "23456", "34567", 100)
			if !ok || got.status != test.status || got.receiptSource != "platform" || got.platformReceiptHash != platformReceiptHash(body) {
				t.Fatalf("receipt = %+v, want platform %s", got, test.status)
			}
			if test.prize == nil && got.prize != nil || test.prize != nil && (got.prize == nil || *test.prize != *got.prize) {
				t.Fatalf("prize = %+v, want %+v", got.prize, test.prize)
			}
		})
	}
}

func TestLotteryPlatformReceiptTimeBoundary(t *testing.T) {
	now := time.Now()
	receipts := &lotteryPlatformReceipts{
		joined:  &lotteryPlatformReceipt{hash: "joined", at: now, startedAt: now.Add(-time.Second)},
		settled: &lotteryPlatformDrawReceipt{result: lotteryBrowserResult{platformReceiptHash: "settled"}, at: now},
	}
	if _, _, ok := receipts.joinedSince(now.Add(-time.Millisecond)); ok {
		t.Fatal("request started before click was accepted because its response arrived after click")
	}
	if _, ok := receipts.settledSince(now.Add(time.Millisecond)); ok {
		t.Fatal("settled receipt before participation was accepted")
	}
	if hash, at, ok := receipts.joinedSince(now.Add(-time.Second)); !ok || hash != "joined" || !at.Equal(now) {
		t.Fatalf("current joined receipt = %q, %t", hash, ok)
	}
	if result, ok := receipts.settledSince(now); !ok || result.platformReceiptHash != "settled" {
		t.Fatalf("current settled receipt = %+v, %t", result, ok)
	}
}

func TestLotteryDrawReadTimeFollowsOriginalCountdown(t *testing.T) {
	openedAt := time.Unix(1800000000, 0)
	sample := lotteryPanelSample{
		lotteryPanelStats: lotteryPanelStats{CountdownSeconds: new(29)},
		readAt:            openedAt.Add(700 * time.Millisecond),
	}
	for _, confirmation := range []time.Duration{2900 * time.Millisecond, 6900 * time.Millisecond} {
		want := openedAt.Add(34700 * time.Millisecond)
		if got := sample.drawReadTime(openedAt.Add(confirmation)); !got.Equal(want) {
			t.Errorf("confirmation after %v: draw read at %v, want %v", confirmation, got, want)
		}
	}
	confirmedLate := openedAt.Add(32 * time.Second)
	if got, want := sample.drawReadTime(confirmedLate), confirmedLate.Add(305*time.Second); !got.Equal(want) {
		t.Fatalf("expired countdown: draw read at %v, want %v", got, want)
	}
}

func TestBrowserLotteryReportsSameActivityReceiptsAfterJoinedBadge(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	t.Run("original panel stays open", func(t *testing.T) {
		checkBrowserLotteryReceipt(t, chromium, lotteryReceiptFixtureOptions{showJoinedBadge: true}, "lost", nil)
	})
	t.Run("panel removed and reopened", func(t *testing.T) {
		checkBrowserLotteryReceipt(t, chromium, lotteryReceiptFixtureOptions{removeOnJoin: true, showJoinedBadge: true}, "lost", nil)
	})
	t.Run("successful response without joined badge", func(t *testing.T) {
		checkBrowserLotteryReceipt(t, chromium, lotteryReceiptFixtureOptions{}, "unconfirmed", nil)
	})
	t.Run("unreadable countdown prevents participation", func(t *testing.T) {
		checkBrowserLotteryReceipt(t, chromium, lotteryReceiptFixtureOptions{showJoinedBadge: true, hideClock: true}, "skip", nil)
	})
	t.Run("confirmed draw takes priority over contradictory page text", func(t *testing.T) {
		checkBrowserLotteryReceipt(t, chromium, lotteryReceiptFixtureOptions{
			showJoinedBadge: true, luckyInfo: `{"prize_type":1,"grant_count":7}`,
		}, "won", &lotteryBrowserPrize{Kind: "diamond", Quantity: 7})
	})
}

func TestLotteryConfirmsPreCutoffParticipationAfterCutoff(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	for _, test := range []struct {
		name       string
		rejectJoin bool
		want       string
	}{
		{"accepted before cutoff", false, "lost"},
		{"no accepted platform receipt", true, "unconfirmed"},
	} {
		t.Run(test.name, func(t *testing.T) {
			page, err := chromium.NewPage()
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() { _ = page.Close() })
			room := taskRoom{WebRID: "12345", RoomID: "23456", LotteryID: "34567", EndTime: time.Now().Unix() + 7,
				preciseSecondJoin: &activityTimingRange{Minimum: 5, Maximum: 5}}
			route, joinBody, drawBody := lotteryReceiptFixture(room, lotteryReceiptFixtureOptions{
				showJoinedBadge: true, confirmAfterCutoff: true, rejectJoin: test.rejectJoin,
			})
			if err := page.Route("**/*", route); err != nil {
				t.Fatal(err)
			}
			ctx, cancel := context.WithTimeout(context.Background(), 18*time.Second)
			defer cancel()
			var joined *browserTaskPreparation
			result := runBrowserLottery(ctx, page, room, 3, func(stage string, preparation browserTaskPreparation) apiResponse {
				if stage == "joined" {
					joined = &preparation
				}
				return apiResponse{Code: 200}
			})
			window, err := page.Evaluate(`() => window.clickedInTime === true && window.confirmedAfterCutoff === true`)
			if err != nil || window != true || result.status != test.want {
				t.Fatalf("cutoff fixture = %v (%v), outcome = %+v, want %s", window, err, result, test.want)
			}
			if test.rejectJoin {
				if joined != nil {
					t.Fatalf("late badge without a successful receipt recorded participation: %+v", joined)
				}
				return
			}
			if joined == nil || joined.receiptSource != "platform" || joined.platformReceiptHash != platformReceiptHash([]byte(joinBody)) ||
				!joined.joinedAt.Before(time.Unix(room.EndTime, 0)) || result.receiptSource != "platform" ||
				result.platformReceiptHash != platformReceiptHash([]byte(drawBody)) {
				t.Fatalf("participation = %+v, draw = %+v", joined, result)
			}
		})
	}
}

func TestFansClubLotteryInsufficientBalanceEndsBeforeParticipation(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	page, err := chromium.NewPage()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = page.Close() })
	room := taskRoom{WebRID: "12345", RoomID: "23456", LotteryID: "34567", EndTime: time.Now().Unix() + 20,
		LotteryType: new(float64(browserFansClubLotteryType))}
	route, _, _ := lotteryReceiptFixture(room, lotteryReceiptFixtureOptions{rechargeAfterEnrollment: true})
	if err := page.Route("**/*", route); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	var stages []string
	result := runBrowserLottery(ctx, page, room, 3, func(stage string, preparation browserTaskPreparation) apiResponse {
		stages = append(stages, stage)
		if stage == "prepared" && preparation.spendDiamonds != 1 {
			t.Errorf("prepared spend = %d, want one diamond reservation", preparation.spendDiamonds)
		}
		return apiResponse{Code: 200}
	})
	if result.status != lotteryInsufficientBalanceStatus || !slices.Equal(stages, []string{"prepared"}) {
		t.Fatalf("browser result = %+v, stages = %v", result, stages)
	}
	checkedAfterEnrollment, err := page.Evaluate(`() => window.enrollmentClicks === 1 && performance.now() - window.enrolledAt >= 2000`)
	if err != nil || checkedAfterEnrollment != true {
		t.Fatalf("one enrollment followed by a two-second wait: %v, err = %v", checkedAfterEnrollment, err)
	}
}

func TestActiveCheckUserRightQueryRetriesWhenPageDoesNotPoll(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	page, err := chromium.NewPage()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = page.Close() })
	room := taskRoom{WebRID: "12345", RoomID: "23456", LotteryID: "34567", EndTime: time.Now().Unix() + 4}
	detailURL := liveHome + strings.TrimPrefix(lotteryDetailsPath, "/") + "?room_id=" + room.RoomID
	drawBody := fmt.Sprintf(`{"data":{"lottery_info":{"lottery_id":%s,"room_id":%s,"draw_time":%d,"real_draw_time":%d,"prize_info":{"name":"active item"}},"user_lucky_info":{"prize_type":1,"grant_count":9}},"extra":{"now":%d},"status_code":0}`,
		room.LotteryID, room.RoomID, room.EndTime, room.EndTime, room.EndTime*1000)
	var drawAttempts int
	html := fmt.Sprintf(`<!doctype html>
		<button class="dVxrjT_h" onclick="document.querySelector('#lottery_close_cotainer').hidden=false">福袋</button>
		<div id="lottery_close_cotainer" hidden><div>00:03</div><button onclick="join()">一键发评论参与福袋</button></div>
		<script>
		fetch(%q);
		async function join() {
			await fetch(%q, {method:'POST', body:%q});
			document.querySelector('#lottery_close_cotainer').innerHTML = '<div>已参与</div>';
		}
		</script>`, detailURL, lotteryJoinReceiptPath, "condition_type=6&lottery_id="+room.LotteryID)
	if err := page.Route("**/*", func(route playwright.Route) {
		reqURL := route.Request().URL()
		switch {
		case reqURL == liveHome+room.WebRID:
			_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("text/html; charset=utf-8"), Body: html})
		case reqURL == detailURL:
			_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("application/json"), Body: fmt.Sprintf(`{"status_code":0,"data":{"lottery_info":{"lottery_id_str":%q,"draw_time":%d,"conditions":[{"type":3},{"type":6}]}}}`, room.LotteryID, room.EndTime)})
		case reqURL == liveHome+lotteryJoinReceiptPath[1:]:
			_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("application/json"), Body: fmt.Sprintf(`{"data":{},"extra":{"now":%d},"status_code":0}`, time.Now().UnixMilli())})
		case strings.Contains(reqURL, lotteryDrawReceiptPath[1:]):
			drawAttempts++
			if drawAttempts == 1 {
				_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("application/json"), Body: `{"status_code":10001}`})
				return
			}
			_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("application/json"), Body: drawBody})
		default:
			_ = route.Abort()
		}
	}); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()
	result := runBrowserLottery(ctx, page, room, 3, func(string, browserTaskPreparation) apiResponse {
		return apiResponse{Code: 200}
	})
	if drawAttempts != 2 || result.status != "won" || result.receiptSource != "platform" || result.prize == nil || result.prize.Quantity != 9 {
		t.Fatalf("active check_user_right attempts = %d, result = %+v", drawAttempts, result)
	}
}

func checkBrowserLotteryReceipt(t *testing.T, chromium playwright.Browser, options lotteryReceiptFixtureOptions, wantStatus string, wantPrize *lotteryBrowserPrize) {
	t.Helper()
	page, err := chromium.NewPage()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = page.Close() })
	const webID, roomID, lotteryID = "12345", "23456", "34567"
	room := taskRoom{WebRID: webID, RoomID: roomID, LotteryID: lotteryID, EndTime: time.Now().Unix() + 6}
	route, joinBody, drawBody := lotteryReceiptFixture(room, options)
	if err := page.Route("**/*", route); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 16*time.Second)
	defer cancel()
	var stages []string
	result := runBrowserLottery(ctx, page, room, 3, func(stage string, preparation browserTaskPreparation) apiResponse {
		stages = append(stages, stage)
		if stage == "joined" && (preparation.receiptSource != "platform" || preparation.platformReceiptHash != platformReceiptHash([]byte(joinBody))) {
			t.Errorf("unexpected participation evidence: %+v", preparation)
		}
		return apiResponse{Code: 200}
	})
	if options.hideClock {
		if len(stages) != 0 || result.status != wantStatus {
			t.Fatalf("unreadable countdown advanced to stages %v, result %+v", stages, result)
		}
		return
	}
	confirmationOpens, err := page.Evaluate("window.confirmationOpens")
	if err != nil || fmt.Sprint(confirmationOpens) != "1" {
		t.Fatalf("confirmation panel was reopened %v times, err = %v", confirmationOpens, err)
	}
	if !options.showJoinedBadge {
		if !slices.Equal(stages, []string{"prepared"}) || result.status != wantStatus {
			t.Fatalf("network response without the joined label advanced to stages %v, result %+v", stages, result)
		}
		return
	}
	if !slices.Equal(stages, []string{"prepared", "joined"}) || result.status != wantStatus ||
		result.receiptSource != "platform" || result.platformReceiptHash != platformReceiptHash([]byte(drawBody)) {
		t.Fatalf("stages = %v, draw = %+v", stages, result)
	}
	if wantPrize != nil && (result.prize == nil || *result.prize != *wantPrize) {
		t.Fatalf("draw prize = %+v, want %+v", result.prize, wantPrize)
	}
	if readBefore := time.Unix(room.EndTime, 0).Add(4 * time.Second); time.Now().Before(readBefore) {
		t.Fatal("draw settled before the original countdown grace period")
	}
	if options.removeOnJoin {
		reopened, err := page.Evaluate("window.reopened")
		if err != nil || fmt.Sprint(reopened) != "1" {
			t.Fatalf("draw panel was reopened %v times, err = %v", reopened, err)
		}
	}
}

type lotteryReceiptFixtureOptions struct {
	removeOnJoin            bool
	showJoinedBadge         bool
	hideClock               bool
	rechargeAfterEnrollment bool
	confirmAfterCutoff      bool
	rejectJoin              bool
	luckyInfo               string
}

func lotteryReceiptFixture(room taskRoom, options lotteryReceiptFixtureOptions) (func(playwright.Route), string, string) {
	detailPath := lotteryDetailsPath + "?room_id=" + room.RoomID
	drawPath := lotteryDrawReceiptPath + "?room_id=" + room.RoomID + "&lottery_id=" + room.LotteryID
	joinBody := fmt.Sprintf(`{"data":{},"extra":{"now":%d},"status_code":0}`, time.Now().UnixMilli())
	if options.rejectJoin {
		joinBody = `{"status_code":1}`
	}
	luckyInfo := options.luckyInfo
	if luckyInfo == "" {
		luckyInfo = "null"
	}
	drawBody := fmt.Sprintf(`{"data":{"lottery_info":{"lottery_id":%s,"room_id":%s,"draw_time":%d,"real_draw_time":%d,"prize_info":{"name":"fixture item"}},"user_lucky_info":%s},"extra":{"now":%d},"status_code":0}`,
		room.LotteryID, room.RoomID, room.EndTime, room.EndTime, luckyInfo, room.EndTime*1000)
	conditions, button := `[{"type":3},{"type":6}]`, `<button onclick="participate()">一键发评论参与福袋</button>`
	if options.rechargeAfterEnrollment {
		conditions, button = `[{"type":8}]`, `<button onclick="enroll()">加入粉丝团 1钻</button><div id="recharge-web"></div>`
	}
	detailBody := fmt.Sprintf(`{"status_code":0,"data":{"lottery_info":{"lottery_id_str":%q,"draw_time":%d,"conditions":%s}}}`,
		room.LotteryID, room.EndTime, conditions)
	html := fmt.Sprintf(`<!doctype html>
		<button class="dVxrjT_h" onclick="openPanel()">福袋</button>
		<div id="lottery_close_cotainer" hidden><div id="lottery-clock"></div>%s</div>
		<script>
		let panel = document.querySelector('#lottery_close_cotainer');
	const detail = %q, draw = %q, expires = %d, removeOnJoin = %t, showJoinedBadge = %t, hideClock = %t, confirmAfterCutoff = %t;
		let participated = false;
		let completedParticipationRequest = false;
		window.confirmationOpens = 0;
		window.reopened = 0;
		window.enrollmentClicks = 0;
		function enroll() {
			window.enrollmentClicks++;
			window.enrolledAt = performance.now();
			document.querySelector('#recharge-web').textContent = '钻石余额不足';
		}
		const clock = document.querySelector('#lottery-clock');
		function updateClock() {
		const seconds = Math.max(0, Math.floor((expires - Date.now()) / 1000)) + (confirmAfterCutoff ? 3 : 0);
			clock.textContent = String(Math.floor(seconds / 60)).padStart(2, '0') + ':' + String(seconds %% 60).padStart(2, '0');
		}
		if (!hideClock) {
			updateClock();
			setInterval(updateClock, 100);
		}
		fetch(detail);
		async function showDraw() {
			await fetch(draw);
			panel.textContent = '没抽中福袋';
		}
		async function openPanel() {
		if (participated && completedParticipationRequest && panel.isConnected && (Date.now() < expires || confirmAfterCutoff)) {
				window.confirmationOpens++;
				panel.hidden = false;
			if (showJoinedBadge) {
				const showConfirmation = () => {
					window.confirmedAfterCutoff = Date.now() >= expires;
					panel.innerHTML = '<div>已参与</div>';
				};
				if (confirmAfterCutoff && Date.now() < expires) setTimeout(showConfirmation, expires - Date.now() + 100);
				else showConfirmation();
			}
				if (removeOnJoin) setTimeout(() => panel.remove(), 800);
				return;
			}
			if (!participated || !removeOnJoin) {
				panel.hidden = false;
				return;
			}
			if (Date.now() < expires || panel.isConnected) return;
			window.reopened++;
			panel = document.createElement('div');
			panel.id = 'lottery_close_cotainer';
			document.body.append(panel);
			await fetch(detail);
			await showDraw();
		}
		async function participate() {
			participated = true;
		window.clickedInTime = Date.now() < expires;
			await fetch(%q, {method: 'POST', body: %q});
			completedParticipationRequest = true;
		if (!removeOnJoin) setTimeout(showDraw, Math.max(0, expires - Date.now()) + (confirmAfterCutoff ? 2300 : 100));
		}
	</script>`, button, detailPath, drawPath, room.EndTime*1000, options.removeOnJoin, options.showJoinedBadge, options.hideClock, options.confirmAfterCutoff, lotteryJoinReceiptPath, "condition_type=6&lottery_id="+room.LotteryID)
	return func(route playwright.Route) {
		body, media := "", "application/json"
		switch route.Request().URL() {
		case liveHome + room.WebRID:
			body, media = html, "text/html; charset=utf-8"
		case liveHome + detailPath[1:]:
			body = detailBody
		case liveHome + lotteryJoinReceiptPath[1:]:
			body = joinBody
		case liveHome + drawPath[1:]:
			body = drawBody
		default:
			_ = route.Abort()
			return
		}
		_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: &media, Body: body})
	}, joinBody, drawBody
}
