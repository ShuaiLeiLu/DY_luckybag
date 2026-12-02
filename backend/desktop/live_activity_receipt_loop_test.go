package main

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/mxschmitt/playwright-go"
)

// Playwright APIRequestContext uses its own transport, outside Chromium page routing.
type receiptLoopContext struct {
	playwright.BrowserContext
	feed   string
	room   taskRoom
	detail string
}

func (fixture *receiptLoopContext) NewPage() (playwright.Page, error) {
	page, err := fixture.BrowserContext.NewPage()
	if err != nil {
		return nil, err
	}
	return receiptLoopPage{Page: page, context: fixture}, nil
}

func (fixture *receiptLoopContext) Request() playwright.APIRequestContext {
	return collectionDetailTestClient{get: func(endpoint string, _ ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
		address, err := url.Parse(endpoint)
		if err != nil || address.Scheme != "https" || address.Host != "live.douyin.com" {
			return nil, fmt.Errorf("unexpected fixture request destination")
		}
		var body string
		switch address.Path {
		case liveAccountProfilePath:
			body = `{"status_code":0,"user":{"id_str":"7","is_anonymous":false}}`
		case liveSelfAccountPath:
			body = `{"status_code":0,"data":{"id_str":"7","is_anonymous":false}}`
		case collectionFeedPath:
			body = fixture.feed
		case lotteryDetailsPath, redBagDetailsPath:
			want := lotteryDetailsPath
			if fixture.room.RedBagID != "" {
				want = redBagDetailsPath
			}
			if address.Path != want || address.Query().Get("room_id") != fixture.room.RoomID {
				return nil, fmt.Errorf("activity detail does not match the fixture feed")
			}
			body = fixture.detail
		default:
			return nil, fmt.Errorf("unexpected fixture request path")
		}
		return collectionDetailTestResponse{
			status: http.StatusOK, media: "application/json",
			body: body,
		}, nil
	}}
}

type receiptLoopPage struct {
	playwright.Page
	context *receiptLoopContext
}

func (page receiptLoopPage) Context() playwright.BrowserContext { return page.context }

func TestWorkspaceActivityReceiptLoop(t *testing.T) {
	fixtureURL := os.Getenv("ZHISUAN_TEST_RECEIPT_API")
	if fixtureURL == "" {
		t.Skip("requires the disposable receipt fixture API")
	}
	origin, err := url.Parse(fixtureURL)
	if err != nil || origin.Scheme != "http" || origin.Hostname() != "127.0.0.1" || origin.Port() == "" || origin.Port() == "8788" {
		t.Fatal("the fixture must use its disposable loopback API")
	}
	var windows []struct {
		UserID     int64 `json:"userId"`
		WindowID   int64 `json:"windowId"`
		TemplateID int64 `json:"templateId"`
	}
	if json.Unmarshal([]byte(os.Getenv("ZHISUAN_TEST_RECEIPT_WINDOWS")), &windows) != nil || len(windows) != 2 {
		t.Fatal("missing two fixture window/template pairs")
	}
	var tokens []string
	if json.Unmarshal([]byte(os.Getenv("ZHISUAN_TEST_RECEIPT_SESSIONS")), &tokens) != nil || len(tokens) != len(windows) || tokens[0] == "" || tokens[1] == "" || tokens[0] == tokens[1] {
		t.Fatal("missing distinct disposable fixture sessions")
	}
	chromium := launchIsolatedChromium(t)
	verifyLateConfirmation := os.Getenv("ZHISUAN_TEST_LOTTERY_LATE_CONFIRMATION") == "1"
	var lateParticipationSaved atomic.Bool
	end := time.Now().Unix() + 75
	lottery := taskRoom{WebRID: "81001", RoomID: "82001", LotteryID: "83001", EndTime: end}
	red := taskRoom{WebRID: "81002", RoomID: "82002", RedBagID: "83002", EndTime: end}
	lotteryRoute, joinedBody, drawnBody := lotteryReceiptFixture(lottery, lotteryReceiptFixtureOptions{
		removeOnJoin: !verifyLateConfirmation, showJoinedBadge: true, confirmAfterCutoff: verifyLateConfirmation,
		luckyInfo: `{"prize_type":2,"grant_count":2}`,
	})
	redRoute, redDetail := receiptLoopRedBagRoute(red)
	rooms := []taskRoom{lottery, red}
	routes := []func(playwright.Route){lotteryRoute, redRoute}
	details := []string{
		fmt.Sprintf(`{"status_code":0,"data":{"lottery_info":{"lottery_id_str":%q,"draw_time":%d,"lucky_count":4,"conditions":[{"type":3},{"type":6}]}}}`, lottery.LotteryID, end),
		redDetail,
	}
	ctx, cancel := context.WithTimeout(context.Background(), 104*time.Second)
	defer cancel()
	var tasks [2]liveLotteryRunMember
	var workspaces [2]*Workspace
	verifyIdleClose := os.Getenv("ZHISUAN_TEST_IDLE_MATCH_CLOSE") == "1"
	for i, mode := range []string{"liveLottery", "liveRedBag"} {
		if verifyLateConfirmation && i != 0 {
			break
		}
		workspace := newWorkspace()
		workspaces[i] = workspace
		window := windows[i]
		workspace.token, workspace.userID = tokens[i], window.UserID
		allowUpload := make(chan struct{})
		matchSessions := make(chan *liveAccountSession, 2)
		upstream := workspace.client.Transport
		workspace.client.Transport = matchResultTransport(func(request *http.Request) (*http.Response, error) {
			if verifyIdleClose {
				switch request.URL.Path {
				case "/api/v2/addLiveRoom":
					select {
					case <-allowUpload:
					case <-request.Context().Done():
						return nil, request.Context().Err()
					}
				case "/api/manager/assignRoom":
					workspace.mu.Lock()
					for _, task := range workspace.liveLottery {
						select {
						case matchSessions <- task.accountSession:
						default:
						}
					}
					workspace.mu.Unlock()
				}
			}
			local := request.Clone(request.Context())
			local.URL.Host, local.Host = origin.Host, origin.Host
			var lateJoin bool
			var stage string
			if verifyLateConfirmation && i == 0 && request.URL.Path == "/api/manager/liveLotteryUpdate" && request.GetBody != nil {
				requestBody, err := request.GetBody()
				if err != nil {
					return nil, err
				}
				var update struct {
					Status           string `json:"status"`
					Message          string `json:"message"`
					JoinedObservedAt int64  `json:"joinedObservedAt"`
				}
				err = json.NewDecoder(requestBody).Decode(&update)
				requestBody.Close()
				if err != nil {
					return nil, err
				}
				lateJoin = update.Status == "joined" && update.JoinedObservedAt > 0 && update.JoinedObservedAt < end*1000 && time.Now().Unix() >= end
				if update.Status != "next" {
					stage = update.Status
					t.Logf("lottery %s at cutoff offset %d ms (pre-cutoff receipt after cutoff: %v): %s",
						stage, time.Now().UnixMilli()-end*1000, lateJoin, update.Message)
				}
			}
			response, err := upstream.RoundTrip(local)
			if stage != "" && err == nil && response.StatusCode != http.StatusOK {
				t.Logf("lottery %s returned HTTP %d", stage, response.StatusCode)
			}
			if lateJoin && err == nil && response.StatusCode == http.StatusOK {
				lateParticipationSaved.Store(true)
			}
			if verifyIdleClose && err == nil && request.URL.Path == "/api/manager/assignRoom" {
				body, readErr := io.ReadAll(response.Body)
				response.Body.Close()
				if readErr != nil {
					return nil, readErr
				}
				t.Logf("%s assignment: %s", mode, body)
				response.Body = io.NopCloser(bytes.NewReader(body))
			}
			return response, err
		})
		if verifyIdleClose {
			settings := workspace.requestWithToken(ctx, "POST", "/api/diagnostics/set", "application/json",
				strings.NewReader(`{"value":{"closeBrowserWhenNoMatch":true}}`), 5*time.Second, tokens[i])
			if settings.Code != 200 {
				t.Fatalf("%s diagnostics (%d): %s", mode, settings.Code, settings.Message)
			}
		}
		browserContext, err := chromium.NewContext(playwright.BrowserNewContextOptions{ServiceWorkers: playwright.ServiceWorkerPolicyBlock})
		if err != nil {
			t.Fatal(err)
		}
		room := rooms[i]
		feed := fmt.Sprintf(`{"status_code":0,"data":[{"data":{"id_str":%q,"user_count":"83","owner":{"web_rid":%q},"others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":%t,"has_ongoing_lucky_money":%t}}}}]}`,
			room.RoomID, room.WebRID, room.LotteryID != "", room.RedBagID != "")
		if err := browserContext.AddCookies(parseCollectionCookieHeader("sessionid=fixture")); err != nil {
			t.Fatal(err)
		}
		if err := browserContext.Route("**/*", func(route playwright.Route) {
			switch route.Request().URL() {
			case liveHome:
				_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("text/html"), Body: fmt.Sprintf(`<script>fetch(%q)</script>`, collectionFeedPath)})
			case liveHome + strings.TrimPrefix(collectionFeedPath, "/"):
				_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("application/json"), Body: feed})
			default:
				routes[i](route)
			}
		}); err != nil {
			t.Fatal(err)
		}
		directory := t.TempDir()
		workspace.browsers.profiles = map[string]*browserProfile{
			directory: {browser: &managedBrowser{context: &receiptLoopContext{BrowserContext: browserContext, feed: feed, room: room, detail: details[i]}}},
		}
		t.Cleanup(func() {
			workspace.mu.Lock()
			for _, job := range workspace.liveLottery {
				job.cancel()
			}
			workspace.clearLotteryCollectionLocked()
			workspace.mu.Unlock()
			workspace.browsers.stop()
		})
		account := liveTaskAccount{WindowID: window.WindowID, TemplateID: window.TemplateID}
		reply := workspace.liveLotteryRequest(ctx, tokens[i], "liveCollectionScope", map[string]any{
			"accounts": []liveTaskAccount{account}, "taskType": "bound",
		})
		var scope struct{ Scope string }
		if reply.Code != 200 || json.Unmarshal(reply.Data, &scope) != nil || scope.Scope != []string{"lottery", "redBag"}[i] {
			t.Fatalf("%s scope (%d): %s", mode, reply.Code, reply.Message)
		}
		var batch struct{ Tasks []liveLotteryRunMember }
		reply = workspace.startTaskAfterCollection(ctx, tokens[i], 15*time.Second, func(startup chan error) apiResponse {
			return workspace.beginGroupCollectionLocked([]string{directory}, scope.Scope, startup)
		}, func() apiResponse {
			result := workspace.liveLotteryRequest(ctx, tokens[i], "startLiveLotteryBatch", map[string]any{
				"accounts": []liveTaskAccount{account}, "windowTemplates": true,
			})
			if result.Code == 200 && json.Unmarshal(result.Data, &batch) == nil && len(batch.Tasks) == 1 {
				workspace.attachLiveLotteryTasks(tokens[i], 0, 0, batch.Tasks, map[int64]string{window.WindowID: directory})
			}
			return result
		})
		if reply.Code != 200 || len(batch.Tasks) != 1 || batch.Tasks[0].ID <= 0 {
			t.Fatalf("%s start (%d): %s", mode, reply.Code, reply.Message)
		}
		tasks[i] = batch.Tasks[0]
		if verifyIdleClose {
			var initialSession *liveAccountSession
			select {
			case initialSession = <-matchSessions:
			case <-time.After(3 * time.Second):
				t.Fatalf("%s did not request the first assignment", mode)
			}
			if initialSession == nil {
				t.Fatalf("%s had no initial task page", mode)
			}
			closed := false
			for deadline := time.Now().Add(3 * time.Second); time.Now().Before(deadline) && ctx.Err() == nil; {
				initialSession.mu.Lock()
				closed = initialSession.closed
				initialSession.mu.Unlock()
				if closed {
					break
				}
				waitLotteryTick(ctx, 50*time.Millisecond)
			}
			if !closed {
				t.Fatalf("%s did not close its task page on no match", mode)
			}
			close(allowUpload)
			select {
			case idle := <-matchSessions:
				if idle != nil {
					t.Fatalf("%s opened a browser before receiving a new match", mode)
				}
			case <-time.After(8 * time.Second):
				t.Fatalf("%s stopped requesting rooms while its window was closed", mode)
			}
			t.Logf("%s closed its task page, kept collecting, and requested another match without opening prematurely", mode)
		}
	}
	want := map[int64]string{tasks[0].ID: "won"}
	if !verifyLateConfirmation {
		want[tasks[1].ID] = "won"
	}
	var lastStates [2]string
	for len(want) > 0 && ctx.Err() == nil {
		for i, task := range tasks {
			status, waiting := want[task.ID]
			if !waiting {
				continue
			}
			reply := workspaces[i].liveLotteryRequest(ctx, tokens[i], "liveLotteryStatus", map[string]any{"id": task.ID})
			var state liveLotteryTaskState
			if reply.Code != 200 || json.Unmarshal(reply.Data, &state) != nil {
				t.Fatalf("%s status (%d): %s", task.TaskType, reply.Code, reply.Message)
			}
			lastStates[i] = state.Status
			if state.Progress != nil && state.Progress.LastResult == status {
				delete(want, task.ID)
			}
		}
		if len(want) > 0 {
			waitLotteryTick(ctx, 250*time.Millisecond)
		}
	}
	if len(want) != 0 {
		t.Fatalf("worker outcomes missing for %v, last statuses %v", want, lastStates)
	}
	if verifyLateConfirmation {
		if !lateParticipationSaved.Load() {
			t.Fatal("did not submit the same activity's pre-cutoff participation after cutoff")
		}
		t.Log("the normal task saved a pre-cutoff platform participation receipt after the cutoff")
	}
	for _, workspace := range workspaces {
		if workspace == nil {
			continue
		}
		workspace.mu.Lock()
		collection := workspace.lotteryCollectionStateLocked()
		workspace.mu.Unlock()
		if collection.Submitted != 1 {
			t.Fatalf("expected exactly one automatic discovery upload, got %+v", collection)
		}
	}
	t.Logf("E366_FIXTURE_HASHES %s %s", platformReceiptHash([]byte(joinedBody)), platformReceiptHash([]byte(drawnBody)))
}

func receiptLoopRedBagRoute(room taskRoom) (func(playwright.Route), string) {
	detail := redBagDetailsPath + "?room_id=" + room.RoomID
	roomHTML := fmt.Sprintf(`<button class="redpacket-short-touch" onclick="document.querySelector('#short_touch_land_redpacket_land').hidden=false">红包</button>
		<div id="short_touch_land_redpacket_land" hidden><iframe src="/receipt-fixture-panel"></iframe></div><script>fetch(%q)</script>`, detail)
	panelHTML := fmt.Sprintf(`<div class="scale_container"><raw-text>红包40共4份点赞0次抢红包本小时已送人气票</raw-text>
		<x-view class="snatch_button_container" accessibility-label="抢" user-interaction-enabled="true" onclick="claim()">抢</x-view></div>
		<script>function claim() {
			const panel = document.querySelector('.scale_container');
			const remaining = Math.max(0, %d - Date.now());
			const clock = document.createElement('x-view');
			clock.className = 'count_down_canvas_container_exp';
			clock.textContent = Math.floor(remaining / 1000) + '秒';
			panel.append(clock);
			setTimeout(() => panel.querySelector('raw-text').textContent = '未中奖', remaining + 100);
			setTimeout(() => panel.querySelector('raw-text').textContent = '恭喜中奖获得7钻已放入账户', remaining + 1600);
		}</script>`, room.EndTime*1000)
	detailBody := fmt.Sprintf(`{"status_code":0,"data":[{"box_id_str":%q,"send_time":%d,"delay_time":180,"title":"钻石红包","diamond_count":40,"business_type":2,"biz_extra":"{\"box_tab_type\":7,\"tags\":[\"\",\"\",\"4份\"]}"}]}`,
		room.RedBagID, (room.EndTime-180)*1000)
	return func(route playwright.Route) {
		contentType, body := "text/html; charset=utf-8", ""
		switch route.Request().URL() {
		case liveHome + room.WebRID:
			body = roomHTML
		case liveHome + "receipt-fixture-panel":
			body = panelHTML
		case liveHome + detail[1:]:
			contentType, body = "application/json", detailBody
		default:
			_ = route.Abort()
			return
		}
		_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: &contentType, Body: body})
	}, detailBody
}
