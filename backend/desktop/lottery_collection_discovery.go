package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"slices"
	"sort"
	"strconv"
	"sync"
	"time"

	"github.com/mxschmitt/playwright-go"
)

func discoverCollectionRooms(ctx context.Context, page playwright.Page, readFeed func() collectionRoomIDs) (collectionRoomIDs, error) {
	requests := make(chan playwright.Request, 16)
	frame := page.MainFrame()
	started := float64(time.Now().UnixMilli())
	fromFeed := func(request playwright.Request, after float64) bool {
		target := liveRoomResponseURL(request, frame, after)
		if target == nil || target.Path != collectionFeedPath {
			return false
		}
		referer, valid := officialLiveURL(request.Headers()["referer"])
		return valid && referer == liveHome
	}
	enqueue := func(request playwright.Request) {
		select {
		case requests <- request:
		default:
		}
	}
	// A request that fails before receiving a response has no Playwright start timestamp.
	var observed sync.Map
	onStarted := func(request playwright.Request) {
		if fromFeed(request, 0) {
			observed.Store(request, struct{}{})
		}
	}
	onFinished := func(request playwright.Request) {
		observed.Delete(request)
		if fromFeed(request, started) {
			enqueue(request)
		}
	}
	onFailed := func(request playwright.Request) {
		if _, seen := observed.LoadAndDelete(request); seen {
			enqueue(request)
		}
	}
	page.OnRequest(onStarted)
	page.OnRequestFinished(onFinished)
	page.OnRequestFailed(onFailed)
	defer page.RemoveListener("request", onStarted)
	defer page.RemoveListener("requestfinished", onFinished)
	defer page.RemoveListener("requestfailed", onFailed)
	if err := loadBackgroundBrowserPage(page, liveHome); err != nil {
		var status roomHTTPError
		if errors.As(err, &status) && status == http.StatusTooManyRequests {
			return collectionRoomIDs{}, errCollectionRateLimited
		}
		if errors.Is(err, errPlaywrightPage) || (errors.As(err, &status) && status >= 500 && status < 600) {
			return collectionRoomIDs{}, errCollectionDiscoveryRetry
		}
		return collectionRoomIDs{}, err
	}
	timer := time.NewTimer(5 * time.Second)
	defer timer.Stop()
	discoveryDeadline := time.Now().Add(30 * time.Second)
	fallbackTimer := timer.C
	var feedDeadline <-chan time.Time
	var candidates collectionRoomIDs
	var visibleRooms <-chan []string
	var fallbackRooms []string
	var requestedFeed <-chan collectionRoomIDs
	feedFailed := false
	feedUnauthorized := false
	var feedTimer *time.Timer
	defer func() {
		if feedTimer != nil {
			feedTimer.Stop()
		}
	}()
	startFeedWindow := func() {
		if feedDeadline == nil {
			feedTimer = time.NewTimer(min(collectionFeedWindow, time.Until(discoveryDeadline)))
			feedDeadline = feedTimer.C
			fallbackTimer, visibleRooms = nil, nil
		}
	}
	for {
		select {
		case <-ctx.Done():
			return collectionRoomIDs{}, ctx.Err()
		case <-feedDeadline:
			if ctx.Err() != nil {
				return collectionRoomIDs{}, ctx.Err()
			}
			if current, valid := officialLiveURL(page.URL()); page.IsClosed() || !valid || current != liveHome {
				return collectionRoomIDs{}, nil
			}
			return candidates, nil
		case <-fallbackTimer:
			fallbackTimer = nil
			if current, valid := officialLiveURL(page.URL()); page.IsClosed() || !valid || current != liveHome {
				return collectionRoomIDs{}, nil
			}
			if len(fallbackRooms) != 0 {
				return collectionRoomIDs{Lottery: fallbackRooms, RedBag: fallbackRooms}, ctx.Err()
			}
			if readFeed != nil && !feedFailed && !feedUnauthorized && ctx.Err() == nil {
				result := make(chan collectionRoomIDs, 1)
				requestedFeed = result
				go func() { result <- readFeed() }()
			}
			found := make(chan []string, 1)
			visibleRooms = found
			linkWait := 25 * time.Second
			if feedFailed {
				linkWait = time.Second
			}
			go func() {
				found <- visibleCollectionRoomLinks(page, linkWait)
			}()
		case rooms := <-visibleRooms:
			visibleRooms = nil
			if len(rooms) == 0 && feedFailed {
				return collectionRoomIDs{}, errCollectionDiscoveryRetry
			}
			if len(rooms) == 0 || feedFailed {
				return collectionRoomIDs{Lottery: rooms, RedBag: rooms}, nil
			}
			// Visible links can render before the homepage sends its marked activity list.
			fallbackRooms = rooms
			timer.Reset(time.Until(discoveryDeadline))
			fallbackTimer = timer.C
		case rooms := <-requestedFeed:
			requestedFeed = nil
			if rooms.rateLimited {
				return collectionRoomIDs{}, errCollectionRateLimited
			}
			if current, valid := officialLiveURL(page.URL()); ctx.Err() == nil && !page.IsClosed() && valid && current == liveHome &&
				!feedFailed && !feedUnauthorized && feedDeadline == nil && len(rooms.Lottery)+len(rooms.RedBag) != 0 {
				candidates.mergeFeed(rooms)
				startFeedWindow()
			}
		case request := <-requests:
			if current, valid := officialLiveURL(page.URL()); valid && current == liveHome {
				if request.Failure() != nil {
					feedFailed = true
					continue
				}
				rooms, marked := collectionRoomsFromFeed(request)
				candidates.mergeFeed(rooms)
				if marked {
					startFeedWindow()
					continue
				}
				if response, err := request.ExistingResponse(); err == nil && response != nil {
					status := response.Status()
					if status == http.StatusTooManyRequests {
						return collectionRoomIDs{}, errCollectionRateLimited
					}
					feedUnauthorized = feedUnauthorized || status == http.StatusUnauthorized
					feedFailed = feedFailed || status == http.StatusForbidden || status >= 500 && status < 600
				}
			}
		}
	}
}

func collectionRoomsFromFeed(request playwright.Request) (collectionRoomIDs, bool) {
	var reply collectionFeedResponse
	if !readBrowserResponse(request, &reply) {
		return collectionRoomIDs{}, false
	}
	return reply.rooms()
}

func decodeVerifiedCollectionFeed(body []byte) (collectionRoomIDs, int, bool) {
	var reply collectionFeedResponse
	if json.Unmarshal(body, &reply) != nil || reply.StatusCode == nil {
		return collectionRoomIDs{}, 0, false
	}
	rooms, _ := reply.rooms()
	unverified := func(id string) bool {
		_, ok := rooms.entries[id]
		return !ok
	}
	rooms.Lottery = slices.DeleteFunc(rooms.Lottery, unverified)
	rooms.RedBag = slices.DeleteFunc(rooms.RedBag, unverified)
	return rooms, len(reply.Data), true
}

func readCollectionFeed(request playwright.APIRequestContext, endpoint string) collectionRoomIDs {
	body, err := readAccountInventoryResponse(request, endpoint, 2<<20)
	if err != nil {
		return collectionRoomIDs{rateLimited: errors.Is(err, errBrowserRequestRateLimited)}
	}
	rooms, _, ok := decodeVerifiedCollectionFeed(body)
	if !ok {
		return collectionRoomIDs{}
	}
	return rooms
}

type collectionFeedResponse struct {
	StatusCode *int               `json:"status_code"`
	Data       collectionFeedData `json:"data"`
}

type collectionFeedData []json.RawMessage

func (data *collectionFeedData) UnmarshalJSON(raw []byte) error {
	items, err := decodeCollectionFeedData(raw)
	if err != nil {
		return err
	}
	*data = items
	return nil
}

func decodeCollectionFeedData(raw []byte) ([]json.RawMessage, error) {
	raw = bytes.TrimSpace(raw)
	if len(raw) == 0 || bytes.Equal(raw, []byte("null")) {
		return nil, nil
	}
	switch raw[0] {
	case '[':
		var items []json.RawMessage
		if err := json.Unmarshal(raw, &items); err != nil {
			return nil, err
		}
		return items, nil
	case '{':
		var object map[string]json.RawMessage
		if err := json.Unmarshal(raw, &object); err != nil {
			return nil, err
		}
		if nested, exists := object["data"]; exists {
			if items, err := decodeCollectionFeedData(nested); err == nil && len(items) != 0 {
				return items, nil
			}
		}
		keys := make([]string, 0, len(object))
		for key := range object {
			if _, err := strconv.ParseUint(key, 10, 64); err == nil {
				keys = append(keys, key)
			}
		}
		sort.Slice(keys, func(i, j int) bool {
			left, _ := strconv.ParseUint(keys[i], 10, 64)
			right, _ := strconv.ParseUint(keys[j], 10, 64)
			return left < right
		})
		items := make([]json.RawMessage, 0, len(keys))
		for _, key := range keys {
			items = append(items, object[key])
		}
		return items, nil
	default:
		return nil, errors.New("unsupported collection feed data container")
	}
}

func (reply collectionFeedResponse) rooms() (collectionRoomIDs, bool) {
	if reply.StatusCode != nil && *reply.StatusCode != 0 {
		return collectionRoomIDs{}, false
	}
	seenLottery := make(map[string]bool, len(reply.Data))
	seenRedBag := make(map[string]bool, len(reply.Data))
	var rooms collectionRoomIDs
	found := false
	for _, raw := range reply.Data {
		var element struct {
			Data struct {
				browserRoomData
				Owner struct {
					WebRID browserNumericID `json:"web_rid"`
				} `json:"owner"`
				Others struct {
					Benefit struct {
						HasLottery any `json:"has_ongoing_lottery"`
						HasRedBag  any `json:"has_ongoing_lucky_money"`
					} `json:"web_enter_benefit_point_data"`
				} `json:"others"`
			} `json:"data"`
		}
		if json.Unmarshal(raw, &element) != nil {
			continue
		}
		benefit := element.Data.Others.Benefit
		found = found || benefit.HasLottery != nil || benefit.HasRedBag != nil
		id := string(element.Data.Owner.WebRID)
		if !liveRoomID.MatchString(id) {
			continue
		}
		if entry := element.Data.browserRoomData.entry(); reply.StatusCode != nil && liveRoomID.MatchString(entry.RoomID) {
			rooms.addEntry(id, entry)
		}
		if activityFeedFlag(benefit.HasLottery) && !seenLottery[id] {
			seenLottery[id] = true
			rooms.Lottery = append(rooms.Lottery, id)
		}
		if activityFeedFlag(benefit.HasRedBag) && !seenRedBag[id] {
			seenRedBag[id] = true
			rooms.RedBag = append(rooms.RedBag, id)
		}
	}
	return rooms, found
}

func activityFeedFlag(flag any) bool {
	switch value := flag.(type) {
	case bool:
		return value
	case string:
		return value != ""
	case float64:
		return value != 0
	}
	return false
}

func visibleCollectionRoomLinks(page playwright.Page, wait time.Duration) []string {
	result, err := page.WaitForFunction(`() => {
		const rooms = new Set();
		for (const link of document.querySelectorAll('a[href]')) {
			if (!link.getClientRects().length) continue;
			try {
				const url = new URL(link.getAttribute('href'), document.baseURI);
				if (url.origin === 'https://live.douyin.com' && /^\/[0-9]{1,20}\/?$/.test(url.pathname)) {
					rooms.add(url.pathname.split('/')[1]);
				}
			} catch {}
		}
		return rooms.size ? [...rooms] : false;
	}`, nil, playwright.PageWaitForFunctionOptions{Timeout: playwright.Float(float64(wait.Milliseconds()))})
	if err != nil {
		return nil
	}
	defer result.Dispose()
	if current, valid := officialLiveURL(page.URL()); !valid || current != liveHome {
		return nil
	}
	value, err := result.JSONValue()
	links, ok := value.([]any)
	if err != nil || !ok {
		return nil
	}
	rooms := make([]string, 0, len(links))
	for _, item := range links {
		if id, ok := item.(string); ok && liveRoomID.MatchString(id) {
			rooms = append(rooms, id)
		}
	}
	return rooms
}

func (workspace *Workspace) uncollectedActivityRooms(ctx context.Context, token string, roomIDs collectionRoomIDs) (collectionRoomIDs, error) {
	payload, _ := json.Marshal(struct {
		collectionRoomIDs
		RequireExecutionDetails bool `json:"requireExecutionDetails"`
	}{collectionRoomIDs: roomIDs, RequireExecutionDetails: true})
	result := workspace.requestWithToken(ctx, "POST", "/api/v2/checkLiveRoom", "application/json", bytes.NewReader(payload), 5*time.Second, token)
	if result.Retryable {
		return collectionRoomIDs{}, errCollectionCheckRetry
	}
	if result.Code != 200 {
		return collectionRoomIDs{}, errors.New(result.Message)
	}
	var data collectionRoomIDs
	if json.Unmarshal(result.Data, &data) != nil {
		return collectionRoomIDs{}, errCollectionCheckRetry
	}
	restrict := func(requested, reply []string) []string {
		pending := make(map[string]bool, len(reply))
		for _, room := range reply {
			pending[room] = true
		}
		rooms := make([]string, 0, len(reply))
		for _, room := range requested {
			if pending[room] {
				rooms = append(rooms, room)
			}
		}
		return rooms
	}
	return collectionRoomIDs{
		Lottery: restrict(roomIDs.Lottery, data.Lottery),
		RedBag:  restrict(roomIDs.RedBag, data.RedBag),
		entries: roomIDs.entries,
	}, nil
}
