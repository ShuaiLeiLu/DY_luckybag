package main

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"math"
	mrand "math/rand/v2"
	"net/http"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

const (
	httpCollectVisitDelayMin = 200 * time.Millisecond
	httpCollectVisitDelayMax = 700 * time.Millisecond
	httpCollectFeedDelayMin  = 1500 * time.Millisecond
	httpCollectFeedDelayMax  = 3500 * time.Millisecond
)

type httpCollectionCookiePool struct {
	mu      sync.Mutex
	cookies []string
	cursor  int
}

func newHTTPCollectionCookiePool(cookies []string) *httpCollectionCookiePool {
	return &httpCollectionCookiePool{cookies: append([]string{}, cookies...)}
}

func (pool *httpCollectionCookiePool) next() (string, int) {
	pool.mu.Lock()
	defer pool.mu.Unlock()
	if len(pool.cookies) == 0 {
		return "", 0
	}
	ck := pool.cookies[pool.cursor%len(pool.cookies)]
	pool.cursor++
	return ck, len(pool.cookies)
}

func (pool *httpCollectionCookiePool) invalidate(cookie string) int {
	pool.mu.Lock()
	defer pool.mu.Unlock()
	pool.cookies = slices.DeleteFunc(pool.cookies, func(item string) bool { return item == cookie })
	return len(pool.cookies)
}

func readCollectionHTTPBody(ctx context.Context, endpoint, cookieHeader, referer string, signABogus bool, secCHUA string, maxBytes int64) ([]byte, int, error) {
	callCtx, cancel := context.WithTimeout(ctx, 8*time.Second)
	defer cancel()
	targetURL := endpoint
	if signABogus {
		targetURL = signDouyinCollectionURL(endpoint, cookieHeader, collectionCookieAccountUserAgent)
	}
	request, err := http.NewRequestWithContext(callCtx, http.MethodGet, targetURL, nil)
	if err != nil {
		return nil, 0, err
	}
	for name, value := range collectionCookieAccountHeaders(cookieHeader) {
		request.Header.Set(name, value)
	}
	request.Header.Set("Accept-Language", "zh-CN,zh;q=0.9,en-GB;q=0.8,en-US;q=0.7,en;q=0.6")
	request.Header.Set("Cache-Control", "no-cache")
	request.Header.Set("Pragma", "no-cache")
	request.Header.Set("Sec-CH-UA-Platform", `"Windows"`)
	if secCHUA != "" {
		request.Header.Set("Sec-CH-UA", secCHUA)
	}
	if referer != "" {
		request.Header.Set("Referer", referer)
	}
	response, err := collectionCookieHTTPClient.Do(request)
	if err != nil {
		return nil, 0, err
	}
	defer response.Body.Close()
	status := response.StatusCode
	switch status {
	case http.StatusUnauthorized, http.StatusForbidden, http.StatusTooManyRequests:
		return nil, status, nil
	case http.StatusMovedPermanently, http.StatusFound, http.StatusSeeOther, http.StatusTemporaryRedirect, http.StatusPermanentRedirect:
		return nil, status, nil
	case http.StatusOK:
	default:
		return nil, status, nil
	}
	if strings.HasPrefix(strings.ToLower(response.Header.Get("Content-Type")), "text/html") {
		return nil, http.StatusForbidden, nil
	}
	body, err := io.ReadAll(io.LimitReader(response.Body, maxBytes+1))
	if err != nil || int64(len(body)) > maxBytes {
		return nil, 0, errors.New("collection HTTP response read failed")
	}
	return body, http.StatusOK, nil
}

func readCollectionFeedHTTP(ctx context.Context, endpoint, cookieHeader string) (collectionRoomIDs, int, int, error) {
	// 1:1 with 2.0.10 worker.jsc getLiveRoom: /webcast/feed/ is NOT signed with a_bogus/msToken.
	body, status, err := readCollectionHTTPBody(
		ctx, endpoint, cookieHeader, liveHome, false,
		`"Chromium";v="130", "Not:A - Brand";v="24"`, 2<<20,
	)
	if err != nil {
		return collectionRoomIDs{}, 0, 0, err
	}
	if status == http.StatusTooManyRequests {
		return collectionRoomIDs{rateLimited: true}, 0, status, nil
	}
	if status != http.StatusOK {
		return collectionRoomIDs{}, 0, status, nil
	}
	var reply collectionFeedResponse
	if json.Unmarshal(body, &reply) != nil || reply.StatusCode == nil {
		return collectionRoomIDs{}, 0, 0, errors.New("invalid feed JSON")
	}
	scanned := len(reply.Data)
	rooms, _ := reply.rooms()
	unverified := func(id string) bool {
		_, ok := rooms.entries[id]
		return !ok
	}
	rooms.Lottery = slices.DeleteFunc(rooms.Lottery, unverified)
	rooms.RedBag = slices.DeleteFunc(rooms.RedBag, unverified)
	return rooms, scanned, http.StatusOK, nil
}

func readCollectionRoomDetailsHTTP(ctx context.Context, baseOrigin, cookieHeader, webRID string, entry browserRoomEntry, wanted collectionKinds) (activities browserActivities, denial int) {
	if !liveRoomID.MatchString(webRID) || !liveRoomID.MatchString(entry.RoomID) || strings.Trim(entry.RoomID, "0") == "" {
		return activities, 0
	}
	if baseOrigin == "" {
		baseOrigin = liveHome
	}
	roomReferer := liveHome + webRID
	for _, detail := range []struct {
		kind       collectionKinds
		path       string
		query      string
		signABogus bool
		secCHUA    string
	}{
		{
			// 1:1 with 2.0.10 worker.jsc getLotteryInfo: query_from=1 + msToken + a_bogus + Referer live.douyin.com/<webRid>.
			kind:       collectLottery,
			path:       lotteryDetailsPath,
			query:      "?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=web_live&cookie_enabled=true&screen_width=2560&screen_height=1440&browser_language=zh-CN&browser_platform=Win32&browser_name=Chrome&browser_version=143.0.0.0&room_id=" + entry.RoomID + "&query_from=1",
			signABogus: true,
			secCHUA:    `"Google Chrome";v="143", "Chromium";v="143", "Not A(Brand";v="24"`,
		},
		{
			// 1:1 with 2.0.10 worker.jsc getRedBagInfo: no a_bogus + Referer live.douyin.com/<webRid>.
			kind:       collectRedBag,
			path:       redBagDetailsPath,
			query:      "?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=web_live&cookie_enabled=true&screen_width=1680&screen_height=1050&browser_language=zh-CN&browser_platform=MacIntel&browser_name=Chrome&browser_version=142.0.0.0&room_id=" + entry.RoomID,
			signABogus: false,
			secCHUA:    `"Google Chrome";v="142", "Chromium";v="142", "Not A(Brand";v="24"`,
		},
	} {
		if wanted&detail.kind == 0 || ctx.Err() != nil {
			continue
		}
		endpoint := baseOrigin + strings.TrimPrefix(detail.path, "/") + detail.query
		body, status, err := readCollectionHTTPBody(ctx, endpoint, cookieHeader, roomReferer, detail.signABogus, detail.secCHUA, 2<<20)
		if err != nil || status == 0 {
			continue
		}
		if status == http.StatusTooManyRequests || status == http.StatusUnauthorized || status == http.StatusForbidden {
			return activities, status
		}
		if status != http.StatusOK {
			continue
		}
		var reply struct {
			StatusCode *int            `json:"status_code"`
			Data       json.RawMessage `json:"data"`
		}
		if json.Unmarshal(body, &reply) != nil || reply.StatusCode == nil || *reply.StatusCode != 0 {
			continue
		}
		if len(reply.Data) == 0 || ctx.Err() != nil {
			continue
		}
		switch detail.kind {
		case collectLottery:
			var lotteryReply struct {
				Lottery json.RawMessage `json:"lottery_info"`
			}
			if json.Unmarshal(reply.Data, &lotteryReply) == nil {
				if record := browserLotteryRecord(webRID, &entry, nil, decodeBrowserLottery(lotteryReply.Lottery)); record != nil {
					activities.Lotteries = append(activities.Lotteries, *record)
				}
			}
		case collectRedBag:
			var rows []json.RawMessage
			if json.Unmarshal(reply.Data, &rows) == nil {
				activities.RedBags = collectBrowserRedBagRows(rows, webRID, entry.RoomID, time.Now().Unix()+60, entry.viewerCount(nil))
			}
		}
	}
	return activities, 0
}

// runHTTPCookieLotteryCollection mirrors 启航 2.0.10's worker.jsc pure-HTTP collector:
// getCookie -> getLiveRoom (webcast/feed + a_bogus) -> checkLiveRoom -> concurrent taskQueue
// (getLotteryInfo / getRedBagInfo + msToken + a_bogus) -> addLiveRoom. Zero Chromium launched.
func (workspace *Workspace) runHTTPCookieLotteryCollection(ctx context.Context, job *lotteryCollectionJob, token string, headers []string, startup chan error) {
	defer job.cancel()
	headers = normalizeCollectionCookies(headers)
	if len(headers) == 0 {
		if startup != nil {
			startup <- errCollectionCookieMissing
		}
		workspace.finishLotteryCollection(ctx, job, token, errCollectionCookieMissing)
		return
	}
	pool := newHTTPCollectionCookiePool(headers)
	workspace.mu.Lock()
	job.state.AvailableCK = len(headers)
	job.state.TotalCK = len(headers)
	job.state.SourceCount = len(headers)
	job.state.AccountSession = "online"
	workspace.mu.Unlock()
	if startup != nil {
		startup <- nil
	}

	err := workspace.scanHTTPCollectionLoop(ctx, job, token, pool, int(math.Ceil(job.state.ThreadCount)))
	workspace.finishLotteryCollection(ctx, job, token, err)
}

func (workspace *Workspace) scanHTTPCollectionLoop(ctx context.Context, job *lotteryCollectionJob, token string, pool *httpCollectionCookiePool, threads int) (scanErr error) {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	if threads <= 0 {
		threads = defaultCollectionThreads
	}

	var progressMu sync.Mutex
	report := func(checked, lotteries, redBags int) {
		progressMu.Lock()
		defer progressMu.Unlock()
		workspace.mu.Lock()
		job.state.Checked += checked
		job.state.LotteryLiveRoomCount += lotteries
		job.state.RedBagLiveRoomCount += redBags
		job.state.Submitted = job.state.LotteryLiveRoomCount + job.state.RedBagLiveRoomCount
		workspace.mu.Unlock()
	}

	upload := &collectionUploadQueue{ready: make(chan struct{}, 1)}
	uploadFinished := make(chan error, 1)
	go func() {
		err := workspace.uploadCollectedActivities(ctx, token, upload, report)
		uploadFinished <- err
		if err != nil {
			cancel()
		}
	}()
	defer func() {
		cancel()
		if err := <-uploadFinished; err != nil && scanErr == nil {
			scanErr = err
		}
	}()

	check := workspace.browserSessionCheck(ctx, token)
	for {
		if err := check(); err != nil {
			return err
		}
		ck, remaining := pool.next()
		if ck == "" || remaining == 0 {
			return errCollectionCookieMissing
		}
		workspace.mu.Lock()
		scope := workspace.lotteryCollectionScopeLocked()
		job.state.AvailableCK = remaining
		workspace.mu.Unlock()

		roomIDs, scanned, status, err := readCollectionFeedHTTP(ctx, collectionFeedURL, ck)
		if ctx.Err() != nil {
			return ctx.Err()
		}
		if roomIDs.rateLimited || status == http.StatusTooManyRequests {
			return errCollectionRateLimited
		}
		if status == http.StatusUnauthorized || status == http.StatusForbidden {
			left := pool.invalidate(ck)
			workspace.mu.Lock()
			job.state.AvailableCK = left
			workspace.mu.Unlock()
			if left == 0 {
				return errCollectionCookieMissing
			}
			continue
		}
		if err != nil || status != http.StatusOK {
			if !waitLotteryTick(ctx, 2*time.Second+mrand.N(3*time.Second)) {
				return ctx.Err()
			}
			continue
		}
		if scanned > 0 {
			// 1:1 with 2.0.10 worker.jsc: increment collectCount immediately when /webcast/feed/ returns rooms.
			report(scanned, 0, 0)
		}

		switch scope {
		case "lottery":
			roomIDs.RedBag = nil
		case "redBag":
			roomIDs.Lottery = nil
		}

		delay := httpCollectFeedDelayMin + mrand.N(httpCollectFeedDelayMax-httpCollectFeedDelayMin)
		if len(roomIDs.Lottery)+len(roomIDs.RedBag) > 0 {
			pending, checkErr := workspace.uncollectedActivityRooms(ctx, token, roomIDs)
			switch {
			case errors.Is(checkErr, errCollectionCheckRetry):
				delay = collectionCheckRetryInterval
			case checkErr != nil:
				return checkErr
			default:
				if rateLimited := workspace.scanHTTPCollectionBatch(ctx, pool, pending.workItems(), roomIDs.entries, threads, func(a browserActivities) {
					if ctx.Err() == nil {
						upload.add(a)
					}
				}, func(int) {}); rateLimited {
					return errCollectionRateLimited
				}
			}
		}
		if !waitLotteryTick(ctx, delay) {
			return ctx.Err()
		}
	}
}

func (workspace *Workspace) scanHTTPCollectionBatch(ctx context.Context, pool *httpCollectionCookiePool, pending []collectionRoomWork, entries map[string]browserRoomEntry, threads int, submit func(browserActivities), markChecked func(int)) bool {
	if len(pending) == 0 {
		return false
	}
	workers := min(max(threads, 1), len(pending))
	queue := make(chan collectionRoomWork, len(pending))
	for _, item := range pending {
		queue <- item
	}
	close(queue)

	var rateLimited atomic.Bool
	var wg sync.WaitGroup
	for i := 0; i < workers; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for item := range queue {
				if ctx.Err() != nil || rateLimited.Load() {
					return
				}
				entry, ok := entries[item.webRID]
				if !ok {
					continue
				}
				ck, _ := pool.next()
				if ck == "" {
					return
				}
				jitter := httpCollectVisitDelayMin + mrand.N(httpCollectVisitDelayMax-httpCollectVisitDelayMin)
				if !waitLotteryTick(ctx, jitter) {
					return
				}
				activities, denial := readCollectionRoomDetailsHTTP(ctx, liveHome, ck, item.webRID, entry, item.kinds)
				markChecked(1)
				if denial == http.StatusTooManyRequests {
					rateLimited.Store(true)
					return
				}
				if denial == http.StatusUnauthorized || denial == http.StatusForbidden {
					pool.invalidate(ck)
					continue
				}
				if len(activities.Lotteries)+len(activities.RedBags) > 0 {
					submit(activities)
				}
			}
		}()
	}
	wg.Wait()
	return rateLimited.Load()
}
