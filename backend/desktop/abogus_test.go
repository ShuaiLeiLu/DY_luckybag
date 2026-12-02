package main

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

func TestABogusMatchesOriginal210ByteForByte(t *testing.T) {
	rawURL := "https://live.douyin.com/webcast/feed/?aid=6383&app_name=douyin_web&msToken=testtoken123"
	ent := abogusEntropy{
		timestamp1: 1764640000000,
		timestamp2: 1764640000000 - 5,
		nowMs:      1764640000000,
		nextByte: func(limit int) int {
			return int(0.5 * float64(limit))
		},
	}

	uaWin := "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36"
	wantWin := "O7UfhzU7dNmfCVMbuK2RSX3UGenMrPSyEBToSbqTS58vOZePlSNZMOaAJoq2sGxDsbM0kl3HtdUMbDVczTUkZC9pKmpDuOhRBGInngXL01wvYts0LqRiCwzN7JGb0RtEscKRJ1W6I08OIE5ULqNkUaAHH/NN4OkdBrHVpQRGO2FI2ls9BNFKuxtDE7zqSE=="
	if got := generateABogusWithEntropy(rawURL, "", uaWin, ent); got != wantWin {
		t.Fatalf("WIN a_bogus mismatch:\n got: %s\nwant: %s", got, wantWin)
	}

	uaMac := "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36"
	wantMac := "O7UfhzU7dNmfCVMbuK2seX3UGenMrPSyEBToSbqTS58vOZePlSNZMOaAJoo8sGxvsbM0kl3HznzMbDVczTUkZC9pKmpDuOhRBbxnngXL01wvYts0LqRiCwzN7JGb0RtEscKRJ1W6I08OIE5ULqNkUaAHH/NN4OkdBrHVpQRGO2FI2ls9spMFPLXWjDCeUGahsJR="
	if got := generateABogusWithEntropy(rawURL, "", uaMac, ent); got != wantMac {
		t.Fatalf("MAC a_bogus mismatch:\n got: %s\nwant: %s", got, wantMac)
	}
}

func TestPureHTTPCollectionFeedAndDetailsWithABogus(t *testing.T) {
	futureEnd := time.Now().Add(180 * time.Second).Unix()
	var sawFeedSig, sawLotterySig, sawRedBagSig bool

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Cookie") != "sessionid=ok; msToken=cktoken99" {
			w.WriteHeader(http.StatusUnauthorized)
			return
		}
		q := r.URL.Query()
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/webcast/feed/":
			if q.Get("a_bogus") != "" || q.Get("msToken") != "" || r.Header.Get("Referer") != liveHome {
				w.WriteHeader(http.StatusBadRequest)
				return
			}
			sawFeedSig = true
			_ = json.NewEncoder(w).Encode(map[string]any{
				"status_code": 0,
				"data": []map[string]any{
					{
						"web_rid": "777001",
						"data": map[string]any{
							"id_str":                 "999001",
							"user_count":             120,
							"owner":                  map[string]any{"web_rid": "777001"},
							"others":                 map[string]any{"web_enter_benefit_point_data": map[string]any{"has_ongoing_lottery": true, "has_ongoing_lucky_money": true}},
							"lottery_finish_time":    futureEnd,
							"has_commerce_goods":     false,
							"room_view_stats":        map[string]any{"display_value": 120},
							"short_touch_auth_info":  map[string]any{},
							"has_lottery":            true,
							"has_red_envelope":       true,
							"red_envelope_available": true,
						},
					},
				},
			})
		case "/webcast/lottery/melon/lottery_info/":
			if q.Get("msToken") != "cktoken99" || len(q.Get("a_bogus")) < 100 || r.Header.Get("Referer") != liveHome+"777001" {
				w.WriteHeader(http.StatusBadRequest)
				return
			}
			sawLotterySig = q.Get("room_id") == "999001" && q.Get("query_from") == "1"
			_ = json.NewEncoder(w).Encode(map[string]any{
				"status_code": 0,
				"data": map[string]any{
					"lottery_info": map[string]any{
						"lottery_id_str": "100000000000555001",
						"draw_time":      futureEnd,
						"start_time":     futureEnd - 300,
						"prize_name":     "抖币福袋",
						"prize_count":    100,
						"lucky_count":    10,
						"candidate_num":  50,
						"lottery_type":   1,
						"conditions":     []map[string]any{{"type": 3}},
					},
				},
			})
		case "/webcast/luckybox/box/list/":
			if q.Get("a_bogus") != "" || r.Header.Get("Referer") != liveHome+"777001" {
				w.WriteHeader(http.StatusBadRequest)
				return
			}
			sawRedBagSig = q.Get("room_id") == "999001"
			_ = json.NewEncoder(w).Encode(map[string]any{
				"status_code": 0,
				"data": []map[string]any{
					{
						"box_id_str":    "100000000000666001",
						"send_time":     (futureEnd - 180) * 1000,
						"delay_time":    180,
						"title":         "钻石红包",
						"diamond_count": 200,
						"business_type": 2,
						"biz_extra":     `{"tags":["first","second","20份"]}`,
					},
				},
			})
		default:
			w.WriteHeader(http.StatusNotFound)
		}
	}))
	defer server.Close()

	ctx := context.Background()
	cookie := "sessionid=ok; msToken=cktoken99"
	rooms, scanned, status, err := readCollectionFeedHTTP(ctx, server.URL+"/webcast/feed/?aid=6383", cookie)
	if err != nil || status != http.StatusOK || !sawFeedSig || scanned != 1 || len(rooms.Lottery) != 1 || len(rooms.RedBag) != 1 {
		t.Fatalf("readCollectionFeedHTTP status=%d scanned=%d err=%v sawSig=%v rooms=%+v", status, scanned, err, sawFeedSig, rooms)
	}
	entry := browserRoomEntry{RoomID: "999001", OnlineTotal: json.RawMessage(`120`)}
	activities, denial := readCollectionRoomDetailsHTTP(ctx, server.URL+"/", cookie, "777001", entry, collectLottery|collectRedBag)
	if denial != 0 || !sawLotterySig || !sawRedBagSig {
		t.Fatalf("readCollectionRoomDetailsHTTP denial=%d sawLottery=%v sawRedBag=%v", denial, sawLotterySig, sawRedBagSig)
	}
	if len(activities.Lotteries) != 1 || activities.Lotteries[0].LotteryID != "100000000000555001" {
		t.Fatalf("lotteries = %+v", activities.Lotteries)
	}
	if len(activities.RedBags) != 1 || activities.RedBags[0].RedBagID != "100000000000666001" {
		t.Fatalf("redBags = %+v", activities.RedBags)
	}
}
