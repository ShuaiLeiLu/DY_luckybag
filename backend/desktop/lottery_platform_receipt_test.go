package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"slices"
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
	hash, ok := parseLotteryDrawPlatformReceipt(requestURL, "GET", body, "7714120635794230042", "7714140156407646986", 1796088999)
	digest := sha256.Sum256(body)
	if !ok || hash != hex.EncodeToString(digest[:]) {
		t.Fatalf("valid draw receipt = %q, %t", hash, ok)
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

func TestLotteryPlatformReceiptTimeBoundary(t *testing.T) {
	now := time.Now()
	receipts := &lotteryPlatformReceipts{
		joined:  &lotteryPlatformReceipt{hash: "joined", at: now, startedAt: now.Add(-time.Second)},
		settled: &lotteryPlatformReceipt{hash: "settled", at: now},
	}
	if _, _, ok := receipts.joinedSince(now.Add(-time.Millisecond)); ok {
		t.Fatal("request started before click was accepted because its response arrived after click")
	}
	if _, _, ok := receipts.settledSince(now.Add(time.Millisecond)); ok {
		t.Fatal("settled receipt before participation was accepted")
	}
	if hash, at, ok := receipts.joinedSince(now.Add(-time.Second)); !ok || hash != "joined" || !at.Equal(now) {
		t.Fatalf("current joined receipt = %q, %t", hash, ok)
	}
	if hash, _, ok := receipts.settledSince(now); !ok || hash != "settled" {
		t.Fatalf("current settled receipt = %q, %t", hash, ok)
	}
}

func TestBrowserLotteryReportsSameActivityReceiptsWithoutJoinedBadge(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	page, err := chromium.NewPage()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = page.Close() })
	const webID, roomID, lotteryID = "12345", "23456", "34567"
	room := taskRoom{WebRID: webID, RoomID: roomID, LotteryID: lotteryID, EndTime: time.Now().Unix() + 5}
	detailPath := lotteryDetailsPath + "?room_id=" + roomID
	drawPath := lotteryDrawReceiptPath + "?room_id=" + roomID + "&lottery_id=" + lotteryID
	joinBody := fmt.Sprintf(`{"data":{},"extra":{"now":%d},"status_code":0}`, time.Now().UnixMilli())
	drawBody := fmt.Sprintf(`{"data":{"lottery_info":{"lottery_id":%s,"room_id":%s,"draw_time":%d,"real_draw_time":%d}},"extra":{"now":%d},"status_code":0}`,
		lotteryID, roomID, room.EndTime, room.EndTime, room.EndTime*1000)
	detailBody := fmt.Sprintf(`{"status_code":0,"data":{"lottery_info":{"lottery_id_str":%q,"draw_time":%d,"conditions":[{"type":3},{"type":6}]}}}`,
		lotteryID, room.EndTime)
	html := fmt.Sprintf(`<!doctype html>
		<button class="dVxrjT_h" onclick="panel.hidden = false">福袋</button>
		<div id="lottery_close_cotainer" hidden><button onclick="participate()">一键发评论参与福袋</button></div>
		<script>
		const panel = document.querySelector('#lottery_close_cotainer');
		fetch(%q);
		async function participate() {
			await fetch(%q, {method: 'POST', body: %q});
			setTimeout(async () => {
				await fetch(%q);
				panel.textContent = '没抽中福袋';
			}, Math.max(0, %d - Date.now()) + 100);
		}
		</script>`, detailPath, lotteryJoinReceiptPath, "condition_type=6&lottery_id="+lotteryID, drawPath, room.EndTime*1000)
	if err := page.Route("**/*", func(route playwright.Route) {
		body, media := "", "application/json"
		switch route.Request().URL() {
		case liveHome + webID:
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
	}); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	var stages []string
	result := runBrowserLottery(ctx, page, room, 3, func(stage string, preparation browserTaskPreparation) apiResponse {
		stages = append(stages, stage)
		if stage == "joined" && (preparation.receiptSource != "platform" || preparation.platformReceiptHash != platformReceiptHash([]byte(joinBody))) {
			t.Errorf("unexpected participation evidence: %+v", preparation)
		}
		return apiResponse{Code: 200}
	})
	if !slices.Equal(stages, []string{"prepared", "joined"}) || result.status != "lost" ||
		result.receiptSource != "platform" || result.platformReceiptHash != platformReceiptHash([]byte(drawBody)) {
		t.Fatalf("stages = %v, draw = %+v", stages, result)
	}
}
