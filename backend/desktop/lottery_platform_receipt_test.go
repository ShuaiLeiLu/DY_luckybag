package main

import (
	"crypto/sha256"
	"encoding/hex"
	"testing"
	"time"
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
	body := []byte(`{"data":{"lottery_info":{"lottery_id":7714140156407646986,"draw_time":1796088999,"real_draw_time":1796088997}},"extra":{"now":1796088998395},"status_code":0}`)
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
		{name: "wrong activity", url: requestURL, body: body, drawTime: 1796088998},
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
		joined:  &lotteryPlatformReceipt{hash: "joined", at: now},
		settled: &lotteryPlatformReceipt{hash: "settled", at: now},
	}
	if _, _, ok := receipts.joinedSince(now.Add(time.Millisecond)); ok {
		t.Fatal("joined receipt before click was accepted")
	}
	if _, _, ok := receipts.settledSince(now.Add(time.Millisecond)); ok {
		t.Fatal("settled receipt before participation was accepted")
	}
	if hash, _, ok := receipts.joinedSince(now); !ok || hash != "joined" {
		t.Fatalf("current joined receipt = %q, %t", hash, ok)
	}
	if hash, _, ok := receipts.settledSince(now); !ok || hash != "settled" {
		t.Fatalf("current settled receipt = %q, %t", hash, ok)
	}
}
