package main

import (
	"context"
	"encoding/json"
	"math"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const liveAccountProfilePath = "/aweme/v1/web/user/profile/self/"
const liveSelfAccountPath = "/webcast/user/me/"

type liveSelfAccountResponse struct {
	StatusCode *float64 `json:"status_code"`
	Data       struct {
		ID          string `json:"id_str"`
		IsAnonymous *bool  `json:"is_anonymous"`
	} `json:"data"`
}

func (profile liveSelfAccountResponse) signedIn() bool {
	if profile.StatusCode == nil || *profile.StatusCode != 0 || profile.Data.IsAnonymous == nil || *profile.Data.IsAnonymous {
		return false
	}
	id, err := strconv.ParseUint(profile.Data.ID, 10, 64)
	return err == nil && id > 0
}

type liveAccountSession struct {
	mu          sync.Mutex
	requestTime int64
	offlineAt   int64
	status      string
	closed      bool
}

func observeLiveAccountSession(page playwright.Page, reconnected chan<- struct{}, observe func(*liveAccountSession, string, int64)) *liveAccountSession {
	session := &liveAccountSession{}
	frame := page.MainFrame()
	started := float64(time.Now().UnixMilli())
	page.OnClose(func(playwright.Page) {
		session.mu.Lock()
		session.closed, session.status = true, ""
		session.mu.Unlock()
	})
	page.OnRequestFinished(func(request playwright.Request) {
		address := liveRoomResponseURL(request, frame, started)
		if address == nil || address.RawPath != "" {
			return
		}
		status := readLiveAccountStatus(request, address.Path)
		if status == "" {
			return
		}
		at := int64(request.Timing().StartTime * 1000)
		previous, accepted := session.recordObservation(status, at)
		if !accepted {
			return
		}
		if previous == "offline" && status == "online" {
			select {
			case reconnected <- struct{}{}:
			default:
			}
		}
		if previous != status && observe != nil {
			observe(session, status, at)
		}
	})
	return session
}

func (session *liveAccountSession) recordObservation(status string, at int64) (string, bool) {
	if status == "" {
		return "", false
	}
	session.mu.Lock()
	defer session.mu.Unlock()
	if session.closed || at <= session.requestTime {
		return "", false
	}
	previous := session.status
	session.requestTime, session.status = at, status
	if status == "online" {
		session.offlineAt = 0
	} else if previous != "offline" {
		session.offlineAt = at
	}
	return previous, true
}

func legacyLiveAccountStatus(profile map[string]any) string {
	code, hasCode := profile["status_code"]
	user, hasUser := profile["user"]
	if !hasCode && !hasUser {
		return ""
	}
	// The original checks a numeric zero and a truthy JSON user value.
	if code == float64(0) && user != nil && user != false && user != "" && user != float64(0) {
		return "online"
	}
	return "offline"
}

func readLiveAccountStatus(request playwright.Request, path string) string {
	switch path {
	case liveAccountProfilePath:
		var profile map[string]any
		if !readBrowserResponse(request, &profile) {
			return ""
		}
		return legacyLiveAccountStatus(profile)
	case liveSelfAccountPath:
		var profile liveSelfAccountResponse
		if readBrowserResponse(request, &profile) && profile.signedIn() {
			return "online"
		}
	}
	return ""
}

type liveTaskProfile struct {
	status    string
	mutedDays float64
}

func legacyCommunicationBanDays(profile map[string]any) float64 {
	user, _ := profile["user"].(map[string]any)
	raw, ok := user["user_ban_info"].(string)
	if !ok {
		return 0
	}
	var restriction struct {
		CommunicationBan any `json:"communication_ban"`
	}
	if json.Unmarshal([]byte(raw), &restriction) != nil {
		return 0
	}
	value := unwrapBrowserSingleArray(restriction.CommunicationBan)
	var seconds float64
	switch value := value.(type) {
	case float64:
		seconds = value
	case string:
		seconds = browserStringNumber(value)
	case bool:
		if _, direct := restriction.CommunicationBan.(bool); direct && value {
			seconds = 1
		}
	}
	if math.IsNaN(seconds) || math.IsInf(seconds, 0) {
		return 0
	}
	return seconds / (24 * 60 * 60)
}

func readTaskStartupAccount(ctx context.Context, request playwright.APIRequestContext) liveTaskProfile {
	if ctx.Err() != nil {
		return liveTaskProfile{}
	}
	legacyURL := liveHome + strings.TrimPrefix(liveAccountProfilePath, "/")
	body, err := readAccountInventoryResponse(request, legacyURL, 64<<10)
	var legacy map[string]any
	if err != nil || ctx.Err() != nil || json.Unmarshal(body, &legacy) != nil || legacy == nil {
		return liveTaskProfile{}
	}
	if status := legacyLiveAccountStatus(legacy); status == "online" {
		return liveTaskProfile{status: status, mutedDays: legacyCommunicationBanDays(legacy)}
	}
	// A legacy error with no user record does not identify the current live session.
	modernURL := liveHome + strings.TrimPrefix(liveSelfAccountPath, "/") + liveBrowserQuery
	body, err = readAccountInventoryResponse(request, modernURL, 64<<10)
	var profile liveSelfAccountResponse
	if ctx.Err() != nil {
		return liveTaskProfile{}
	}
	if err == nil && json.Unmarshal(body, &profile) == nil && profile.StatusCode != nil && *profile.StatusCode == 0 && profile.Data.IsAnonymous != nil {
		if *profile.Data.IsAnonymous {
			return liveTaskProfile{status: "offline"}
		}
		if profile.signedIn() {
			return liveTaskProfile{status: "online"}
		}
	}
	if legacy["user"] != nil {
		return liveTaskProfile{status: legacyLiveAccountStatus(legacy)}
	}
	return liveTaskProfile{}
}

type liveAccountObservationResult struct {
	FirstOffline bool   `json:"firstOffline"`
	StopAction   string `json:"stopAction"`
}

func (workspace *Workspace) reportLiveAccountObservation(ctx context.Context, token string, taskID int64, session *liveAccountSession, status string, at int64) liveAccountObservationResult {
	stillRelevant := func() bool {
		if ctx.Err() != nil {
			return false
		}
		if status != "offline" {
			return true
		}
		session.mu.Lock()
		defer session.mu.Unlock()
		return !session.closed && session.offlineAt == at
	}
	if !stillRelevant() {
		return liveAccountObservationResult{}
	}
	input := map[string]any{"id": taskID, "status": status, "observedAt": at, "includeStopAction": true}
	reply := workspace.liveLotteryRequest(ctx, token, "liveAccountObserved", input)
	for delay := 250 * time.Millisecond; reply.Retryable && waitLotteryTick(ctx, delay) && stillRelevant(); delay = min(2*delay, 5*time.Second) {
		reply = workspace.liveLotteryRequest(ctx, token, "liveAccountObserved", input)
	}
	var result liveAccountObservationResult
	if ctx.Err() == nil && reply.Code == 200 {
		if json.Unmarshal(reply.Data, &result) != nil {
			result.FirstOffline = string(reply.Data) == "true"
		}
	}
	return result
}

func (session *liveAccountSession) currentStatus() string {
	if session == nil {
		return ""
	}
	session.mu.Lock()
	defer session.mu.Unlock()
	return session.status
}

func (workspace *Workspace) withLiveAccountStatus(reply apiResponse, token string) apiResponse {
	if reply.Code != 200 || len(reply.Data) == 0 {
		return reply
	}
	var run map[string]json.RawMessage
	if json.Unmarshal(reply.Data, &run) != nil || run == nil {
		return reply
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if token == "" || workspace.token != token {
		return reply
	}
	addStatus := func(task map[string]json.RawMessage) bool {
		var id int64
		if json.Unmarshal(task["id"], &id) != nil {
			return false
		}
		job := workspace.liveLottery[id]
		if job == nil {
			return false
		}
		if job.start != nil && string(task["status"]) == `"waiting"` {
			task["queued"] = json.RawMessage("true")
			return true
		}
		status := job.accountSession.currentStatus()
		if status == "" {
			return false
		}
		task["accountSession"], _ = json.Marshal(status)
		return true
	}
	if rawTasks, isBatch := run["tasks"]; isBatch {
		var tasks []map[string]json.RawMessage
		if json.Unmarshal(rawTasks, &tasks) != nil {
			return reply
		}
		changed := false
		for _, task := range tasks {
			if addStatus(task) {
				changed = true
			}
		}
		if !changed {
			return reply
		}
		run["tasks"], _ = json.Marshal(tasks)
	} else if !addStatus(run) {
		return reply
	}
	reply.Data, _ = json.Marshal(run)
	return reply
}
