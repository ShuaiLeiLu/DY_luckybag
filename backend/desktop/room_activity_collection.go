package main

import (
	"bytes"
	"context"
	"encoding/json"
	"log"
	"net/http"
	"strings"
	"sync"
	"time"
	"unicode/utf8"

	"github.com/mxschmitt/playwright-go"
)

const roomEntryPath = "/webcast/room/web/enter/"
const collectionDetailBusinessRejected = -1

type collectionKinds uint8

const (
	collectLottery collectionKinds = 1 << iota
	collectRedBag
)

type browserActivities struct {
	Lotteries []collectedBrowserLottery `json:"lotteryList,omitempty"`
	RedBags   []collectedBrowserRedBag  `json:"redBagList,omitempty"`
}

func (activities browserActivities) count() int {
	return len(activities.Lotteries) + len(activities.RedBags)
}

type browserRoomEntry struct {
	RoomID      string
	OnlineTotal json.RawMessage
}

type browserRoomData struct {
	RoomID      browserNumericID `json:"id_str"`
	OnlineTotal json.RawMessage  `json:"user_count"`
}

func (room browserRoomData) entry() browserRoomEntry {
	return browserRoomEntry{RoomID: string(room.RoomID), OnlineTotal: room.OnlineTotal}
}

type collectedBrowserLottery struct {
	WebRID      string `json:"webRid"`
	RoomID      string `json:"roomId"`
	LotteryID   string `json:"lotteryId"`
	EndTime     int64  `json:"endTime"`
	LuckyCount  int64  `json:"luckyCount"`
	OnlineTotal *int64 `json:"onlineTotal,omitempty"`
	Type        int    `json:"type"`
	JoinTotal   *int64 `json:"joinTotal,omitempty"`
	PrizeCount  *int64 `json:"prizeCount,omitempty"`
	Average     *int64 `json:"average,omitempty"`
	LotteryName string `json:"lotteryName"`
	PrizeType   int64  `json:"lotteryType"`
	StartTime   *int64 `json:"startTime,omitempty"`
	Conditions  string `json:"conditions,omitempty"`
}

type browserCollectionRequest struct {
	kind    collectionKinds
	roomID  string
	request playwright.Request
}

type browserCollectionObservation struct {
	requests chan browserCollectionRequest
	closed   chan struct{}
	failed   chan struct{}
	stop     func()
	mu       sync.Mutex
	active   map[playwright.Request]browserCollectionRequest
}

func (observed *browserCollectionObservation) awaiting(wanted collectionKinds, roomID string) bool {
	observed.mu.Lock()
	defer observed.mu.Unlock()
	if len(observed.requests) != 0 {
		return true
	}
	for _, event := range observed.active {
		if event.kind == 0 && roomID == "" {
			return true
		}
		if wanted&event.kind != 0 && (roomID == "" || event.roomID == roomID) {
			return true
		}
	}
	return false
}

func (workspace *Workspace) openCollectingRoom(page playwright.Page, destination, token string) error {
	if destination == liveHome {
		return openBrowserPage(page, destination)
	}
	observed := observeBrowserCollection(page, destination)
	if err := openBrowserPage(page, destination); err != nil {
		observed.stop()
		return err
	}
	go func() {
		defer observed.stop()
		ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
		defer cancel()
		waitForBrowserActivities(ctx, page, destination, collectLottery|collectRedBag, observed, 0, nil, func(activities browserActivities) bool {
			if workspace.browserSessionCheck(ctx, token)() != nil {
				return false
			}
			result := workspace.saveBrowserActivities(ctx, token, activities)
			if result.Code != 200 {
				log.Printf("browser activity collection: local API returned %d", result.Code)
			}
			return result.Code == 200
		})
	}()
	return nil
}

func observeBrowserCollection(page playwright.Page, destination string) *browserCollectionObservation {
	webRID := strings.TrimPrefix(destination, liveHome)
	observed := &browserCollectionObservation{
		requests: make(chan browserCollectionRequest, 16),
		closed:   make(chan struct{}),
		failed:   make(chan struct{}, 1),
		active:   make(map[playwright.Request]browserCollectionRequest),
	}
	frame := page.MainFrame()
	started := float64(time.Now().UnixMilli())
	classify := func(request playwright.Request, after float64) (browserCollectionRequest, bool) {
		target := liveRoomResponseURL(request, frame, after)
		if target == nil {
			return browserCollectionRequest{}, false
		}
		referrer, valid := officialLiveURL(request.Headers()["referer"])
		if !valid || referrer != destination {
			return browserCollectionRequest{}, false
		}
		var event browserCollectionRequest
		event.request = request
		switch target.Path {
		case roomEntryPath:
			if values := target.Query()["web_rid"]; len(values) != 1 || values[0] != webRID {
				return browserCollectionRequest{}, false
			}
		case lotteryDetailsPath, redBagDetailsPath:
			values := target.Query()["room_id"]
			if len(values) != 1 || !liveRoomID.MatchString(values[0]) {
				return browserCollectionRequest{}, false
			}
			event.roomID = values[0]
			event.kind = collectLottery
			if target.Path == redBagDetailsPath {
				event.kind = collectRedBag
			}
		default:
			return browserCollectionRequest{}, false
		}
		return event, true
	}
	onRequest := func(request playwright.Request) {
		if event, match := classify(request, -1); match {
			observed.mu.Lock()
			observed.active[request] = event
			observed.mu.Unlock()
		}
	}
	onFinished := func(request playwright.Request) {
		event, match := classify(request, started)
		observed.mu.Lock()
		defer observed.mu.Unlock()
		delete(observed.active, request)
		if match {
			select {
			case observed.requests <- event:
			default:
			}
		}
	}
	onFailed := func(request playwright.Request) {
		observed.mu.Lock()
		defer observed.mu.Unlock()
		if _, tracked := observed.active[request]; tracked {
			delete(observed.active, request)
			select {
			case observed.failed <- struct{}{}:
			default:
			}
		}
	}
	markClosed := sync.OnceFunc(func() { close(observed.closed) })
	onExit := func(playwright.Page) { markClosed() }
	page.OnRequest(onRequest)
	page.OnRequestFinished(onFinished)
	page.OnRequestFailed(onFailed)
	page.OnClose(onExit)
	page.OnCrash(onExit)
	observed.stop = func() {
		page.RemoveListener("request", onRequest)
		page.RemoveListener("requestfinished", onFinished)
		page.RemoveListener("requestfailed", onFailed)
		page.RemoveListener("close", onExit)
		page.RemoveListener("crash", onExit)
	}
	return observed
}

func (workspace *Workspace) saveBrowserActivities(ctx context.Context, token string, activities browserActivities) apiResponse {
	payload, err := json.Marshal(activities)
	if err != nil {
		return apiResponse{Code: 500, Message: "无法保存采集的直播活动"}
	}
	return workspace.saveBrowserActivityPayload(ctx, token, payload)
}

func (workspace *Workspace) saveBrowserActivityPayload(ctx context.Context, token string, payload []byte) apiResponse {
	return workspace.requestWithToken(ctx, "POST", "/api/v2/addLiveRoom", "application/json", bytes.NewReader(payload), 5*time.Second, token)
}

func readCollectionRoomDetails(ctx context.Context, request playwright.APIRequestContext, webRID string, entry browserRoomEntry, wanted collectionKinds, lotterySource ...func() playwright.APIRequestContext) (activities browserActivities, rejected collectionKinds, denial int) {
	if !liveRoomID.MatchString(webRID) || !liveRoomID.MatchString(entry.RoomID) || strings.Trim(entry.RoomID, "0") == "" {
		return activities, 0, 0
	}
	for _, detail := range []struct {
		kind collectionKinds
		path string
	}{{collectLottery, lotteryDetailsPath}, {collectRedBag, redBagDetailsPath}} {
		if wanted&detail.kind == 0 || ctx.Err() != nil {
			continue
		}
		// The original collector uses the internal room ID from the activity feed.
		endpoint := liveHome + strings.TrimPrefix(detail.path, "/") + liveBrowserQuery +
			"&enter_from=web_live&room_id=" + entry.RoomID
		source := request
		if detail.kind == collectLottery && len(lotterySource) != 0 && lotterySource[0] != nil {
			source = lotterySource[0]()
		}
		if source == nil {
			continue
		}
		data, denial := readCollectionDetail(source, endpoint)
		if denial == collectionDetailBusinessRejected {
			// The original collector queues the two kinds independently.
			rejected |= detail.kind
			continue
		}
		if denial != 0 {
			return activities, rejected, denial
		}
		if len(data) == 0 || ctx.Err() != nil {
			continue
		}
		decodeCollectionDetailActivities(detail.kind, webRID, entry, data, &activities)
	}
	return activities, rejected, 0
}

func decodeCollectionDetailActivities(kind collectionKinds, webRID string, entry browserRoomEntry, data json.RawMessage, activities *browserActivities) {
	switch kind {
	case collectLottery:
		var reply struct {
			Lottery json.RawMessage `json:"lottery_info"`
		}
		if json.Unmarshal(data, &reply) == nil {
			if record := browserLotteryRecord(webRID, &entry, nil, decodeBrowserLottery(reply.Lottery)); record != nil {
				activities.Lotteries = append(activities.Lotteries, *record)
			}
		}
	case collectRedBag:
		var rows []json.RawMessage
		if json.Unmarshal(data, &rows) == nil {
			activities.RedBags = collectBrowserRedBagRows(rows, webRID, entry.RoomID, time.Now().Unix()+60, entry.viewerCount(nil))
		}
	}
}

func readCollectionDetail(request playwright.APIRequestContext, endpoint string) (json.RawMessage, int) {
	response, err := request.Get(endpoint, playwright.APIRequestContextGetOptions{
		Timeout:      playwright.Float(5_500),
		MaxRedirects: playwright.Int(0),
	})
	if err != nil {
		return nil, 0
	}
	defer response.Dispose()
	switch status := response.Status(); status {
	case http.StatusUnauthorized, http.StatusForbidden, http.StatusTooManyRequests:
		return nil, status
	case http.StatusMovedPermanently, http.StatusFound, http.StatusSeeOther, http.StatusTemporaryRedirect, http.StatusPermanentRedirect:
		return nil, status
	case http.StatusOK:
	default:
		return nil, 0
	}
	if strings.HasPrefix(strings.ToLower(response.Headers()["content-type"]), "text/html") {
		return nil, http.StatusForbidden
	}
	body, err := response.Body()
	if err != nil || len(body) > 2<<20 {
		return nil, 0
	}
	var reply struct {
		StatusCode *int            `json:"status_code"`
		Data       json.RawMessage `json:"data"`
	}
	if json.Unmarshal(body, &reply) != nil || reply.StatusCode == nil {
		return nil, 0
	}
	if *reply.StatusCode != 0 {
		return nil, collectionDetailBusinessRejected
	}
	return reply.Data, 0
}

func waitForBrowserActivities(ctx context.Context, page playwright.Page, destination string, wanted collectionKinds, observed *browserCollectionObservation, openFor time.Duration, feedEntry *browserRoomEntry, submit func(browserActivities) bool) {
	webRID := strings.TrimPrefix(destination, liveHome)
	var entry *browserRoomEntry
	var waitForEntry <-chan time.Time
	var entrySeen, feedReady bool
	if feedEntry != nil {
		timer := time.NewTimer(2 * time.Second)
		defer timer.Stop()
		waitForEntry = timer.C
	}
	var checkInfo <-chan time.Time
	var stopOpening <-chan time.Time
	var expires time.Time
	if openFor > 0 {
		expires = time.Now().Add(openFor)
		if deadline, timed := ctx.Deadline(); timed {
			expires = minTime(expires, deadline)
		}
		timer := time.NewTimer(time.Until(expires))
		defer timer.Stop()
		stopOpening = timer.C
		ticker := time.NewTicker(time.Second)
		defer ticker.Stop()
		checkInfo = ticker.C
	}
	var opened collectionKinds
	type source struct {
		roomID string
		kind   collectionKinds
	}
	// Keep detail responses in arrival order while the room identity is still being checked.
	pending := make(map[source][]playwright.Request)
	for wanted != 0 {
		if openFor > 0 && stopOpening == nil {
			var roomID string
			if entry != nil {
				roomID = entry.RoomID
			} else if !entrySeen && feedReady && feedEntry != nil {
				roomID = feedEntry.RoomID
			}
			if !observed.awaiting(wanted, roomID) {
				return
			}
		}
		select {
		case <-ctx.Done():
			return
		case <-observed.closed:
			return
		case <-observed.failed:
			continue
		case <-stopOpening:
			stopOpening, checkInfo = nil, nil
			continue
		case <-waitForEntry:
			waitForEntry = nil
			feedReady = true
		case <-checkInfo:
			if !time.Now().Before(expires) {
				checkInfo = nil
				continue
			}
			missing := wanted &^ opened
			if missing == 0 {
				checkInfo = nil
				continue
			}
			if len(observed.requests) != 0 {
				continue
			}
			if feedEntry != nil && !entrySeen && !feedReady {
				for _, kind := range []collectionKinds{collectLottery, collectRedBag} {
					if pending[source{feedEntry.RoomID, kind}] != nil {
						missing &^= kind
					}
				}
				if missing == 0 {
					continue
				}
			}
			if roomUnavailableReason(page, destination, expires) != "" || ctx.Err() != nil {
				return
			}
			if missing&collectLottery != 0 && revealCollectionInfo(ctx, page, destination, "lottery", expires) {
				opened |= collectLottery
			}
			if missing&collectRedBag != 0 && revealCollectionInfo(ctx, page, destination, "redBag", expires) {
				opened |= collectRedBag
			}
			continue
		case event := <-observed.requests:
			current, valid := officialLiveURL(page.URL())
			if !valid || current != destination || page.IsClosed() {
				return
			}
			if event.kind == 0 {
				roomEntry, temporary := readBrowserRoomEntry(event.request)
				if !temporary {
					entrySeen, entry = true, roomEntry
				}
			} else if wanted&event.kind != 0 {
				key := source{event.roomID, event.kind}
				pending[key] = append(pending[key], event.request)
			}
		}
		room := entry
		// Let the room's own response take precedence over the room ID from the homepage.
		if room == nil && !entrySeen && feedReady && len(observed.requests) == 0 {
			room = feedEntry
		}
		if room == nil {
			continue
		}
		var activities browserActivities
		if wanted&collectLottery != 0 {
			key := source{room.RoomID, collectLottery}
			for _, request := range pending[key] {
				if activity := browserLotteryRecord(webRID, room, feedEntry, readBrowserLottery(request)); activity != nil {
					activities.Lotteries = append(activities.Lotteries, *activity)
					wanted &^= collectLottery
					break
				}
			}
			delete(pending, key)
		}
		if wanted&collectRedBag != 0 {
			key := source{room.RoomID, collectRedBag}
			for _, request := range pending[key] {
				if records := readBrowserRedBags(request, webRID, room.RoomID, room.viewerCount(feedEntry)); len(records) != 0 {
					activities.RedBags = records
					wanted &^= collectRedBag
					break
				}
			}
			delete(pending, key)
		}
		current, valid := officialLiveURL(page.URL())
		if !valid || current != destination || page.IsClosed() || ctx.Err() != nil {
			return
		}
		if activities.count() != 0 && !submit(activities) {
			return
		}
	}
}

// This opens the information panel on the collection tab. Participation uses a separate worker.
func revealCollectionInfo(ctx context.Context, page playwright.Page, destination, kind string, expires time.Time) bool {
	iconSelector, panelSelector := activityPanelSelectors(kind)
	if locatorVisible(page.Locator(panelSelector).First()) {
		return true
	}
	icon := page.Locator(iconSelector)
	if count, err := icon.Count(); err != nil || count != 1 || !locatorVisible(icon) {
		return false
	}
	if ctx.Err() != nil || roomUnavailableReason(page, destination, expires) != "" {
		return false
	}
	clickTime := min(time.Until(expires), 800*time.Millisecond)
	if clickTime <= 0 {
		return false
	}
	return icon.Click(playwright.LocatorClickOptions{Timeout: playwright.Float(max(1, float64(clickTime.Milliseconds())))}) == nil
}

func readBrowserRoomEntry(request playwright.Request) (*browserRoomEntry, bool) {
	response, err := request.ExistingResponse()
	if err != nil || response == nil || response.FromServiceWorker() {
		return nil, false
	}
	if status := response.Status(); status != http.StatusOK {
		// A temporary server error gives no information about the room's identity.
		return nil, status >= 500 && status < 600
	}
	var reply struct {
		StatusCode *int `json:"status_code"`
		Data       struct {
			Rooms []browserRoomData `json:"data"`
		} `json:"data"`
	}
	if response.JSON(&reply) != nil || reply.StatusCode == nil || *reply.StatusCode != 0 || len(reply.Data.Rooms) != 1 {
		return nil, false
	}
	entry := reply.Data.Rooms[0].entry()
	if !liveRoomID.MatchString(entry.RoomID) {
		return nil, false
	}
	return &entry, false
}

func (entry *browserRoomEntry) viewerCount(feedEntry *browserRoomEntry) *int64 {
	online := browserLotteryCount(entry.OnlineTotal)
	if online == nil && feedEntry != nil && feedEntry != entry && feedEntry.RoomID == entry.RoomID {
		online = browserLotteryCount(feedEntry.OnlineTotal)
	}
	return online
}

func browserLotteryRecord(webRID string, entry, feedEntry *browserRoomEntry, details *browserLottery) *collectedBrowserLottery {
	if details == nil || details.DrawTime-time.Now().Unix() < 60 {
		return nil
	}
	kind := browserLotteryType(details.Conditions)
	if kind == 0 {
		return nil
	}
	count := browserLotteryOptionalCount(details.LuckyCount)
	if bytes.Equal(details.LuckyCount, []byte(`""`)) || bytes.Equal(details.LuckyCount, []byte("false")) {
		count = new(int64)
	}
	if count == nil {
		return nil
	}
	joinTotal := browserLotteryOptionalCount(details.CandidateCount)
	prizeCount := browserLotteryOptionalCount(details.PrizeCount)
	var average *int64
	switch {
	case prizeCount == nil:
		// Preserve an unknown average for an invalid prize total.
	case len(details.LuckyCount) == 0 || *prizeCount == 0:
		// An absent copies field reports zero even when the prize total is positive.
		average = new(int64)
	case *count > 0:
		value := *prizeCount / *count
		if *prizeCount%*count >= *count/2+*count%2 {
			value++
		}
		average = &value
	}
	lotteryName, prizeType := browserLotteryPrizeInfo(details.PrizeInfo)
	return &collectedBrowserLottery{
		WebRID: webRID, RoomID: entry.RoomID, LotteryID: details.ID, EndTime: details.DrawTime,
		LuckyCount: *count, OnlineTotal: entry.viewerCount(feedEntry), Type: kind,
		JoinTotal: joinTotal, PrizeCount: prizeCount, Average: average,
		LotteryName: lotteryName, PrizeType: prizeType, StartTime: browserLotteryCount(details.StartTime),
		Conditions: string(details.Conditions),
	}
}

func browserLotteryPrizeInfo(raw json.RawMessage) (name string, prizeType int64) {
	var info struct {
		Name json.RawMessage `json:"name"`
		Type json.RawMessage `json:"type"`
	}
	if json.Unmarshal(raw, &info) != nil {
		return "未知奖品", 1
	}
	if json.Unmarshal(info.Name, &name) != nil || strings.TrimSpace(name) == "" || utf8.RuneCountInString(name) > 160 || strings.ContainsRune(name, 0) {
		name = "未知奖品"
	}
	prizeType = 1
	if kind := browserLotteryCount(info.Type); kind != nil && *kind > 0 {
		prizeType = *kind
	}
	return name, prizeType
}

func browserLotteryCount(raw json.RawMessage) *int64 {
	var number json.Number
	if json.Unmarshal(raw, &number) != nil {
		return nil
	}
	count, err := number.Int64()
	if err != nil || count < 0 {
		return nil
	}
	return &count
}

func browserLotteryOptionalCount(raw json.RawMessage) *int64 {
	if len(raw) == 0 || string(raw) == "null" {
		return new(int64)
	}
	return browserLotteryCount(raw)
}
