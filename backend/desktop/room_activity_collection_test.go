package main

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/url"
	"slices"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/mxschmitt/playwright-go"
)

func TestCollectionReleasesBrowserPagesAfterBatch(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	isolated, err := chromium.NewContext(playwright.BrowserNewContextOptions{ServiceWorkers: playwright.ServiceWorkerPolicyBlock})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = isolated.Close() })
	account, err := isolated.NewPage()
	if err != nil {
		t.Fatal(err)
	}
	listing, err := isolated.NewPage()
	if err != nil {
		t.Fatal(err)
	}
	const webRID, roomID = "12345", "100000000012345"
	const lotteryID, redBagID = "100000000000000001", "100000000000000002"
	const tags = `{"tags":["first","second","13份"]}`
	end := time.Now().Add(2 * time.Minute).Unix()
	base := strings.TrimSuffix(liveHome, "/")
	entryURL := base + roomEntryPath + "?web_rid=" + webRID
	lotteryURL := base + lotteryDetailsPath + "?room_id=" + roomID
	redBagURL := base + redBagDetailsPath + "?room_id=" + roomID
	var pageCount atomic.Int32
	if err := isolated.Route("**/*", func(route playwright.Route) {
		contentType := "application/json"
		var body string
		switch route.Request().URL() {
		case liveHome + webRID:
			pageCount.Store(int32(len(isolated.Pages())))
			contentType = "text/html"
			body = fmt.Sprintf(`<script>fetch(%q).then(r=>r.json()).then(()=>Promise.all([fetch(%q), fetch(%q)]))</script>`, entryURL, lotteryURL, redBagURL)
		case entryURL:
			body = fmt.Sprintf(`{"status_code":0,"data":{"data":[{"id_str":%q,"user_count":20}]}}`, roomID)
		case lotteryURL:
			body = fmt.Sprintf(`{"status_code":0,"data":{"lottery_info":{"lottery_id_str":%q,"draw_time":%d,"lucky_count":2,"conditions":[{"type":3}]}}}`, lotteryID, end)
		case redBagURL:
			body = fmt.Sprintf(`{"status_code":0,"data":[{"box_id_str":%q,"send_time":%d,"delay_time":120,"title":"钻石红包","diamond_count":98,"business_type":2,"biz_extra":%q}]}`, redBagID, (end-120)*1000, tags)
		default:
			_ = route.Abort()
			return
		}
		_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String(contentType), Body: body})
	}); err != nil {
		t.Fatal(err)
	}
	workspace := newWorkspace()
	workspace.token = "collection-fixture"
	source := &collectionSource{listing: listing}
	ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
	defer cancel()
	var activities browserActivities
	var checked int
	err = workspace.collectSourceRoomBatch(ctx, workspace.token, source, []*collectionSource{source}, defaultCollectionThreads,
		collectionRoomIDs{Lottery: []string{webRID}, RedBag: []string{webRID}},
		func(result browserActivities) bool {
			activities.Lotteries = append(activities.Lotteries, result.Lotteries...)
			activities.RedBags = append(activities.RedBags, result.RedBags...)
			return true
		},
		func(count, _, _ int) { checked += count },
	)
	if err != nil || checked != 1 || len(activities.Lotteries) != 1 || len(activities.RedBags) != 1 {
		t.Fatalf("collection result = %+v, checked = %d, err = %v", activities, checked, err)
	}
	if got := activities.Lotteries[0]; got.LotteryID != lotteryID || got.WebRID != webRID || got.RoomID != roomID || got.EndTime != end {
		t.Fatalf("lottery identity = %+v", got)
	}
	if got := activities.RedBags[0]; got.RedBagID != redBagID || got.WebRID != webRID || got.RoomID != roomID || got.EndTime != end ||
		got.OnlineTotal == nil || *got.OnlineTotal != 20 {
		t.Fatalf("red bag identity and online total = %+v", got)
	}
	if pageCount.Load() != 3 || len(isolated.Pages()) != 2 || listing.IsClosed() || account.IsClosed() {
		t.Fatalf("pages during collection = %d, after = %d; account/listing must remain open", pageCount.Load(), len(isolated.Pages()))
	}
}

type collectionDetailTestClient struct {
	playwright.APIRequestContext
	get func(string, ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error)
}

func (client collectionDetailTestClient) Get(endpoint string, options ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
	return client.get(endpoint, options...)
}

type collectionDetailTestResponse struct {
	playwright.APIResponse
	status int
	body   string
	media  string
}

func (reply collectionDetailTestResponse) Status() int { return reply.status }
func (reply collectionDetailTestResponse) Body() ([]byte, error) {
	return []byte(reply.body), nil
}
func (reply collectionDetailTestResponse) Headers() map[string]string {
	return map[string]string{"content-type": reply.media}
}
func (reply collectionDetailTestResponse) Dispose() error { return nil }

func TestCollectionFeedAcceptsNumericRoomIdentifiers(t *testing.T) {
	const web = "8300111122223333"
	const room = "8400111122223333"
	for _, sample := range []struct {
		name, wireWeb, wireRoom string
	}{
		{"numeric public ID", web, `"` + room + `"`},
		{"numeric internal ID", `"` + web + `"`, room},
		{"both numeric", web, room},
		{"both strings", `"` + web + `"`, `"` + room + `"`},
	} {
		t.Run(sample.name, func(t *testing.T) {
			body := fmt.Sprintf(`{"status_code":0,"data":[{"data":{"id_str":%s,"user_count":"360","owner":{"web_rid":%s},"others":{"web_enter_benefit_point_data":{"has_ongoing_lucky_money":true}}}}]}`, sample.wireRoom, sample.wireWeb)
			client := collectionDetailTestClient{get: func(string, ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
				return collectionDetailTestResponse{status: http.StatusOK, body: body, media: "application/json"}, nil
			}}
			rooms := readCollectionFeed(client, collectionFeedURL)
			entry, known := rooms.entries[web]
			if !known || entry.RoomID != room || !slices.Equal(rooms.RedBag, []string{web}) {
				t.Fatalf("red bag candidate did not retain its room mapping: %+v", rooms)
			}
			if viewers := entry.viewerCount(nil); viewers == nil || *viewers != 360 {
				t.Fatalf("original numeric viewer count was lost: %v", viewers)
			}
		})
	}
}

func TestCollectionDetailsUsesOriginalFeedRoomIdentity(t *testing.T) {
	const web = "8080"
	entry := browserRoomEntry{RoomID: "91001111222233334444", OnlineTotal: json.RawMessage(`"83"`)}
	now := time.Now().Unix()
	draw := now + 180
	lottery := fmt.Sprintf(`{"status_code":0,"data":{"lottery_info":{"lottery_id_str":91001111222233334445,"draw_time":%d,"lucky_count":3,"conditions":[{"type":3},{"type":6}]}}}`, draw)
	const tags = `{"tags":["first","second","13份"]}`
	red := fmt.Sprintf(`{"status_code":0,"data":[{"box_id_str":91001111222233334446,"send_time":%d,"delay_time":180,"title":"钻石红包","diamond_count":98,"business_type":2,"biz_extra":%q}]}`, now*1000, tags)
	var paths []string
	client := collectionDetailTestClient{get: func(endpoint string, options ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
		address, err := url.Parse(endpoint)
		if err != nil || address.Scheme != "https" || address.Host != "live.douyin.com" {
			t.Fatalf("unexpected activity request endpoint %q", endpoint)
		}
		query := address.Query()
		if query.Get("room_id") != entry.RoomID || query.Has("web_rid") || query.Get("aid") != "6383" || query.Get("enter_from") != "web_live" {
			t.Fatalf("unexpected room query %v", query)
		}
		if len(options) != 1 || options[0].MaxRedirects == nil || *options[0].MaxRedirects != 0 {
			t.Fatal("activity detail requests must not follow redirects")
		}
		paths = append(paths, address.Path)
		body := lottery
		if address.Path == redBagDetailsPath {
			body = red
		}
		return collectionDetailTestResponse{status: http.StatusOK, body: body, media: "application/json"}, nil
	}}
	activities, rejected, denial := readCollectionRoomDetails(context.Background(), client, web, entry, collectLottery|collectRedBag)
	if denial != 0 || rejected != 0 || !slices.Equal(paths, []string{lotteryDetailsPath, redBagDetailsPath}) || len(activities.Lotteries) != 1 || len(activities.RedBags) != 1 {
		t.Fatalf("expected one detail per activity type, got %+v with status %d and paths %v", activities, denial, paths)
	}
	bag, packet := activities.Lotteries[0], activities.RedBags[0]
	if bag.WebRID != web || packet.WebRID != web || bag.RoomID != entry.RoomID || packet.RoomID != entry.RoomID ||
		bag.LotteryID != "91001111222233334445" || packet.RedBagID != "91001111222233334446" || bag.EndTime != draw || packet.EndTime != draw {
		t.Fatalf("activity identity was not preserved: %+v", activities)
	}
	uploaded, err := json.Marshal(activities)
	if err != nil || strings.Count(string(uploaded), `"onlineTotal":83`) != 2 {
		t.Fatalf("the original room's online total must be included in both collected activities: %s, %v", uploaded, err)
	}

	lottery = `{"status_code":10001,"data":{"lottery_info":null}}`
	paths = nil
	activities, rejected, denial = readCollectionRoomDetails(context.Background(), client, web, entry, collectLottery|collectRedBag)
	if rejected != collectLottery || denial != 0 || !slices.Equal(paths, []string{lotteryDetailsPath, redBagDetailsPath}) ||
		len(activities.Lotteries) != 0 || len(activities.RedBags) != 1 {
		t.Fatalf("business rejection must preserve the other activity's detail: %+v, rejected kinds %d, denial %d, paths %v", activities, rejected, denial, paths)
	}
	got := activities.RedBags[0]
	if got.WebRID != packet.WebRID || got.RoomID != packet.RoomID || got.RedBagID != packet.RedBagID || got.EndTime != packet.EndTime {
		t.Fatalf("red bag identity changed after lottery rejection: %+v", got)
	}

	lottery = fmt.Sprintf(`{"status_code":0,"data":{"lottery_info":{"lottery_id_str":"9100\u0000111222233344445","draw_time":%d,"lucky_count":3,"conditions":[{"type":3}]}}}`, draw)
	paths = nil
	activities, rejected, denial = readCollectionRoomDetails(context.Background(), client, web, entry, collectLottery|collectRedBag)
	if denial != 0 || rejected != 0 || !slices.Equal(paths, []string{lotteryDetailsPath, redBagDetailsPath}) ||
		len(activities.Lotteries) != 0 || len(activities.RedBags) != 1 || activities.RedBags[0].RedBagID != packet.RedBagID {
		t.Fatalf("invalid lottery identifier must not block the valid packet: %+v, rejected kinds %d, denial %d, paths %v", activities, rejected, denial, paths)
	}
}

func TestCollectionLotteryWithZeroOrMissingCopies(t *testing.T) {
	const web = "820244"
	const lotteryID = "9400111122202402"
	entry := browserRoomEntry{RoomID: "8400111122202402"}
	draw := time.Now().Unix() + 180
	for _, sample := range []struct {
		name        string
		copiesField string
		prizeCount  int64
		keep        bool
		zeroAverage bool
	}{
		{name: "missing", prizeCount: 21, keep: true, zeroAverage: true},
		{name: "null", copiesField: `,"lucky_count":null`, prizeCount: 21, keep: true},
		{name: "blank", copiesField: `,"lucky_count":""`, prizeCount: 21, keep: true},
		{name: "false", copiesField: `,"lucky_count":false`, prizeCount: 21, keep: true},
		{name: "zero", copiesField: `,"lucky_count":0`, prizeCount: 21, keep: true},
		{name: "string zero", copiesField: `,"lucky_count":"0"`, prizeCount: 21, keep: true},
		{name: "zero prizes and copies", copiesField: `,"lucky_count":0`, keep: true, zeroAverage: true},
		{name: "unparseable copies", copiesField: `,"lucky_count":"n/a"`, prizeCount: 21},
	} {
		t.Run(sample.name, func(t *testing.T) {
			body := fmt.Sprintf(`{"status_code":0,"data":{"lottery_info":{"lottery_id_str":%q,"draw_time":%d,"prize_count":%d,"conditions":[{"type":3},{"type":6}]%s}}}`, lotteryID, draw, sample.prizeCount, sample.copiesField)
			client := collectionDetailTestClient{get: func(string, ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
				return collectionDetailTestResponse{status: http.StatusOK, media: "application/json", body: body}, nil
			}}
			activities, rejected, denial := readCollectionRoomDetails(context.Background(), client, web, entry, collectLottery)
			if denial != 0 || rejected != 0 || (len(activities.Lotteries) == 1) != sample.keep {
				t.Fatalf("unexpected collection result %+v, HTTP denial %d", activities, denial)
			}
			if !sample.keep {
				return
			}
			bag := activities.Lotteries[0]
			if bag.LotteryID != lotteryID || bag.WebRID != web || bag.RoomID != entry.RoomID || bag.EndTime != draw || bag.LuckyCount != 0 ||
				(bag.Average != nil) != sample.zeroAverage || (bag.Average != nil && *bag.Average != 0) {
				t.Fatalf("unexpected lottery %+v", bag)
			}
		})
	}
}

func TestCollectionDetailsRejectsUnconfirmedResponses(t *testing.T) {
	entry := browserRoomEntry{RoomID: "9001"}
	for _, test := range []struct {
		name     string
		reply    collectionDetailTestResponse
		calls    int
		rejected collectionKinds
		denial   int
	}{
		{"empty successful envelopes", collectionDetailTestResponse{status: 200, body: `{"status_code":0,"data":{}}`}, 2, 0, 0},
		{"login needed", collectionDetailTestResponse{status: 401}, 1, 0, 401},
		{"forbidden", collectionDetailTestResponse{status: 403}, 1, 0, 403},
		{"rate limited", collectionDetailTestResponse{status: 429}, 1, 0, 429},
		{"redirect", collectionDetailTestResponse{status: 302}, 1, 0, 302},
		{"business failure", collectionDetailTestResponse{status: 200, body: `{"status_code":10001,"data":{}}`}, 2, collectLottery | collectRedBag, 0},
		{"HTML instead of JSON", collectionDetailTestResponse{status: 200, media: "text/html; charset=utf-8"}, 1, 0, 403},
	} {
		t.Run(test.name, func(t *testing.T) {
			var calls int
			client := collectionDetailTestClient{get: func(string, ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
				calls++
				return test.reply, nil
			}}
			activities, rejected, denial := readCollectionRoomDetails(context.Background(), client, "9000", entry, collectLottery|collectRedBag)
			if activities.count() != 0 || rejected != test.rejected || denial != test.denial || calls != test.calls {
				t.Fatalf("got %+v, rejected kinds %d, status %d, %d calls", activities, rejected, denial, calls)
			}
		})
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	// The empty client detects an unintended request by panicking.
	activities, rejected, denial := readCollectionRoomDetails(ctx, collectionDetailTestClient{}, "9000", entry, collectLottery|collectRedBag)
	if activities.count() != 0 || rejected != 0 || denial != 0 {
		t.Fatalf("cancelled read returned %+v with status %d", activities, denial)
	}
}
