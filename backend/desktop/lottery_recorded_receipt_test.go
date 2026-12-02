package main

import (
	"encoding/json"
	"net/http"
	"net/url"
	"os"
	"strings"
	"testing"
	"time"
)

func TestRecordedLotteryReceipts(t *testing.T) {
	file := os.Getenv("ZHISUAN_TEST_RECORDED_LOTTERY")
	if file == "" {
		t.Skip("requires the historical lottery capture")
	}
	raw, err := os.ReadFile(file)
	if err != nil {
		t.Fatal("cannot read the historical lottery capture")
	}
	var capture struct {
		Room struct {
			ActivityID browserNumericID `json:"lottery_id_str"`
			RoomID     browserNumericID `json:"room_id"`
			DrawAt     int64            `json:"draw_time"`
		} `json:"selection"`
		ClickedAt  time.Time `json:"click_at"`
		ResultText string    `json:"result_panel_text"`
		HTTP       []struct {
			URL      string    `json:"url"`
			Method   string    `json:"method"`
			At       time.Time `json:"at"`
			Resource string    `json:"resource_type"`
			Status   int       `json:"status"`
			Request  string    `json:"request_body"`
			Body     string    `json:"response_body"`
			BodyHash string    `json:"response_sha256"`
			BodySize int       `json:"response_bytes"`
		} `json:"http"`
	}
	if json.Unmarshal(raw, &capture) != nil || capture.Room.ActivityID == "" || capture.Room.RoomID == "" || capture.Room.DrawAt <= 0 || capture.ClickedAt.IsZero() {
		t.Fatal("invalid historical lottery capture")
	}
	const joinedDigest = "b61d0d8d096efad2accfd33374137f5e91d148c0aad7dd676aaef5a4c4f7d247"
	const drawnDigest = "09a9e5358554e7950dd99f9609c22ef882c97e7e0cfa25ba5c17df9ca878cc7e"
	var account browserNumericID
	var candidate browserNumericID
	var joined, drawn time.Time
	for _, event := range capture.HTTP {
		address, err := url.Parse(event.URL)
		if err != nil || address.Scheme != "https" || address.Host != "live.douyin.com" || event.Status != http.StatusOK || event.Resource != "xhr" {
			continue
		}
		body := []byte(event.Body)
		switch address.Path {
		case liveAccountProfilePath:
			var reply struct {
				User struct {
					ID browserNumericID `json:"uid"`
				} `json:"user"`
			}
			if json.Unmarshal(body, &reply) != nil || reply.User.ID == "" {
				t.Fatal("cannot identify the session in the historical capture")
			}
			account = reply.User.ID
		case lotteryJoinReceiptPath:
			hash, ok := parseLotteryJoinPlatformReceipt(event.URL, event.Method, event.Request, body, string(capture.Room.ActivityID))
			if !ok || hash != joinedDigest || hash != event.BodyHash || len(body) != event.BodySize {
				t.Fatal("the unchanged historical participation response did not validate")
			}
			joined = event.At
		case lotteryDrawReceiptPath:
			result, ok := parseLotteryDrawPlatformReceipt(event.URL, event.Method, body, string(capture.Room.RoomID), string(capture.Room.ActivityID), capture.Room.DrawAt)
			if !ok || result.status != "lost" || result.platformReceiptHash != drawnDigest || result.platformReceiptHash != event.BodyHash || len(body) != event.BodySize {
				t.Fatal("the unchanged historical draw response did not validate")
			}
			var reply struct {
				Data struct {
					Candidates []struct {
						ID browserNumericID `json:"user_id"`
					} `json:"candidate_users"`
				} `json:"data"`
			}
			if json.Unmarshal(body, &reply) != nil || len(reply.Data.Candidates) != 1 {
				t.Fatal("expected the single candidate present in this historical response")
			}
			candidate = reply.Data.Candidates[0].ID
			drawn = event.At
		}
	}
	if joined.IsZero() || drawn.IsZero() || joined.Before(capture.ClickedAt) || !drawn.After(joined) || account == "" || candidate != account || !strings.Contains(capture.ResultText, "没抽中福袋") {
		t.Fatal("the historical capture did not establish participation, candidate identity, and the displayed draw outcome")
	}
	t.Log("both unchanged response digests matched; the recorded candidate matched the signed-in account and the same capture displayed a loss")
}
