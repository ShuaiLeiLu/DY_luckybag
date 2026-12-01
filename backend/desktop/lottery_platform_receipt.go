package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"net/url"
	"sync"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const lotteryJoinReceiptPath = "/webcast/lottery/melon/update_user_condition/"
const lotteryDrawReceiptPath = "/webcast/lottery/melon/check_user_right/"

type lotteryPlatformReceipt struct {
	hash      string
	at        time.Time
	startedAt time.Time
}

type lotteryPlatformReceipts struct {
	mu         sync.Mutex
	roomID     string
	lotteryID  string
	joined     *lotteryPlatformReceipt
	settled    *lotteryPlatformReceipt
	onFinished func(playwright.Request)
}

func observeLotteryPlatformReceipts(page playwright.Page, roomID, lotteryID string, drawTime int64) *lotteryPlatformReceipts {
	receipts := &lotteryPlatformReceipts{roomID: roomID, lotteryID: lotteryID}
	receipts.onFinished = func(request playwright.Request) {
		receipts.observe(request, drawTime)
	}
	page.OnRequestFinished(receipts.onFinished)
	return receipts
}

func (receipts *lotteryPlatformReceipts) observe(request playwright.Request, drawTime int64) {
	if request == nil || receipts.lotteryID == "" {
		return
	}
	address, err := url.Parse(request.URL())
	if err != nil || address.Host != "live.douyin.com" {
		return
	}
	switch address.Path {
	case lotteryJoinReceiptPath:
		receipts.observeJoin(request)
	case lotteryDrawReceiptPath:
		receipts.observeDraw(request, drawTime)
	}
}

func (receipts *lotteryPlatformReceipts) observeJoin(request playwright.Request) {
	started := request.Timing().StartTime
	if started <= 0 {
		return
	}
	body, ok := readPlatformReceiptResponse(request)
	if !ok {
		return
	}
	postData, err := request.PostData()
	if err != nil {
		return
	}
	hash, ok := parseLotteryJoinPlatformReceipt(request.URL(), request.Method(), postData, body, receipts.lotteryID)
	if !ok {
		return
	}
	receipt := lotteryPlatformReceipt{hash: hash, at: time.Now(), startedAt: time.UnixMicro(int64(started * 1000))}
	receipts.mu.Lock()
	if receipts.joined == nil || !receipt.startedAt.Before(receipts.joined.startedAt) {
		receipts.joined = &receipt
	}
	receipts.mu.Unlock()
}

func (receipts *lotteryPlatformReceipts) observeDraw(request playwright.Request, drawTime int64) {
	body, ok := readPlatformReceiptResponse(request)
	if !ok {
		return
	}
	hash, ok := parseLotteryDrawPlatformReceipt(request.URL(), request.Method(), body, receipts.roomID, receipts.lotteryID, drawTime)
	if !ok {
		return
	}
	receipt := lotteryPlatformReceipt{hash: hash, at: time.Now()}
	receipts.mu.Lock()
	if receipts.settled == nil || receipt.at.After(receipts.settled.at) {
		receipts.settled = &receipt
	}
	receipts.mu.Unlock()
}

func parseLotteryJoinPlatformReceipt(requestURL, method, postData string, body []byte, lotteryID string) (string, bool) {
	address, err := url.Parse(requestURL)
	if err != nil || address.Host != "live.douyin.com" || address.Path != lotteryJoinReceiptPath || method != "POST" {
		return "", false
	}
	form, err := url.ParseQuery(postData)
	if err != nil || form.Get("lottery_id") != lotteryID || form.Get("condition_type") != "6" {
		return "", false
	}
	var reply struct {
		StatusCode *int `json:"status_code"`
		Extra      struct {
			Now int64 `json:"now"`
		} `json:"extra"`
	}
	if json.Unmarshal(body, &reply) != nil || reply.StatusCode == nil || *reply.StatusCode != 0 || reply.Extra.Now <= 0 {
		return "", false
	}
	return platformReceiptHash(body), true
}

func parseLotteryDrawPlatformReceipt(requestURL, method string, body []byte, roomID, lotteryID string, drawTime int64) (string, bool) {
	address, err := url.Parse(requestURL)
	if err != nil || address.Host != "live.douyin.com" || address.Path != lotteryDrawReceiptPath ||
		method != "GET" || address.Query().Get("lottery_id") != lotteryID ||
		(roomID != "" && address.Query().Get("room_id") != roomID) {
		return "", false
	}
	var reply struct {
		StatusCode *int `json:"status_code"`
		Extra      struct {
			Now int64 `json:"now"`
		} `json:"extra"`
		Data struct {
			LotteryInfo struct {
				LotteryID  json.Number `json:"lottery_id"`
				RoomID     json.Number `json:"room_id"`
				RoomIDText string      `json:"room_id_str"`
				DrawTime   int64       `json:"draw_time"`
				RealDrawAt int64       `json:"real_draw_time"`
			} `json:"lottery_info"`
		} `json:"data"`
	}
	if json.Unmarshal(body, &reply) != nil || reply.StatusCode == nil || *reply.StatusCode != 0 ||
		reply.Data.LotteryInfo.LotteryID.String() != lotteryID ||
		reply.Data.LotteryInfo.RealDrawAt <= 0 ||
		reply.Extra.Now/1000 < reply.Data.LotteryInfo.RealDrawAt {
		return "", false
	}
	info := reply.Data.LotteryInfo
	if roomID != "" && ((info.RoomID != "" && info.RoomID.String() != roomID) || (info.RoomIDText != "" && info.RoomIDText != roomID)) {
		return "", false
	}
	if drawTime > 0 && info.DrawTime != 0 && info.DrawTime != drawTime {
		return "", false
	}
	return platformReceiptHash(body), true
}

func readPlatformReceiptResponse(request playwright.Request) ([]byte, bool) {
	response, err := request.ExistingResponse()
	if err != nil || response == nil || response.Status() != 200 || response.FromServiceWorker() {
		return nil, false
	}
	body, err := response.Body()
	return body, err == nil && len(body) != 0
}

func platformReceiptHash(body []byte) string {
	digest := sha256.Sum256(body)
	return hex.EncodeToString(digest[:])
}

func (receipts *lotteryPlatformReceipts) joinedSince(after time.Time) (string, time.Time, bool) {
	receipts.mu.Lock()
	defer receipts.mu.Unlock()
	if receipts.joined == nil || receipts.joined.startedAt.Before(after) {
		return "", time.Time{}, false
	}
	return receipts.joined.hash, receipts.joined.at, true
}

func (receipts *lotteryPlatformReceipts) settledSince(after time.Time) (string, time.Time, bool) {
	receipts.mu.Lock()
	defer receipts.mu.Unlock()
	if receipts.settled == nil || receipts.settled.at.Before(after) {
		return "", time.Time{}, false
	}
	return receipts.settled.hash, receipts.settled.at, true
}

func (receipts *lotteryPlatformReceipts) waitJoined(ctx context.Context, after, deadline time.Time) (string, time.Time, bool) {
	for {
		if hash, at, ok := receipts.joinedSince(after); ok {
			return hash, at, true
		}
		if ctx.Err() != nil || !time.Now().Before(deadline) || !waitLotteryTick(ctx, 100*time.Millisecond) {
			return "", time.Time{}, false
		}
	}
}

func (receipts *lotteryPlatformReceipts) waitSettled(ctx context.Context, after, deadline time.Time) (string, time.Time, bool) {
	for {
		if hash, at, ok := receipts.settledSince(after); ok {
			return hash, at, true
		}
		if ctx.Err() != nil || !time.Now().Before(deadline) || !waitLotteryTick(ctx, 100*time.Millisecond) {
			return "", time.Time{}, false
		}
	}
}
