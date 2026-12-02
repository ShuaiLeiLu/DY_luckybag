package main

import (
	"context"
	"encoding/json"
	"net/http"
	"os"
	"path/filepath"
	"slices"
	"testing"
	"time"

	"github.com/mxschmitt/playwright-go"
)

func TestBrowserStartupFailureReleasesSlotBeforeRequeue(t *testing.T) {
	workspace := newWorkspace()
	workspace.token = "fixture-session"
	workspace.taskConcurrency = 1
	workspace.browsers.driver = &playwright.Playwright{}
	directory := filepath.Join(t.TempDir(), "cannot-be-a-profile")
	if err := os.WriteFile(directory, nil, 0600); err != nil {
		t.Fatal(err)
	}

	failures := make(chan int64, 2)
	workspace.client.Transport = matchResultTransport(func(request *http.Request) (*http.Response, error) {
		switch request.URL.Path {
		case "/api/manager/liveLotteryStatus":
			return matchResultResponse(`{"id":1,"status":"waiting","taskType":"lottery"}`)
		case "/api/manager/liveLotteryUpdate":
			var report struct {
				Status string `json:"status"`
				Count  int64  `json:"browserStartFailureCount"`
			}
			if err := json.NewDecoder(request.Body).Decode(&report); err != nil {
				t.Error(err)
				return nil, err
			}
			if report.Status != "browserStartError" {
				t.Errorf("startup reported unexpected stage %q", report.Status)
			}
			failures <- report.Count
			if report.Count == 1 {
				return matchResultResponse(`{"id":1,"status":"waiting","browserRetrySeconds":1}`)
			}
			return matchResultResponse(`{"id":1,"status":"failed","closeBrowser":true}`)
		default:
			t.Errorf("unexpected request during startup failure: %s", request.URL.Path)
			return matchResultResponse(`null`)
		}
	})

	run, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	otherStarted := make(chan struct{})
	browserJob := &workspaceLiveLottery{id: 1, cancel: cancel, started: true, running: true}
	other := &workspaceLiveLottery{id: 2, cancel: func() {}, start: func() { close(otherStarted) }}
	workspace.liveLottery = map[int64]*workspaceLiveLottery{1: browserJob, 2: other}
	workspace.liveLotteryPending = []*workspaceLiveLottery{other}
	workspace.liveLotteryRunning = 1
	finished := make(chan struct{})
	go func() {
		defer close(finished)
		workspace.executeLiveLotteryTask(run, browserJob, directory, workspace.token, 1, 1)
	}()

	select {
	case <-otherStarted:
		workspace.mu.Lock()
		workspace.finishLiveLotteryLocked(other)
		workspace.mu.Unlock()
	case <-run.Done():
		t.Fatal("browser retry kept an occupied slot")
	}
	select {
	case <-finished:
	case <-time.After(6 * time.Second):
		t.Fatal("browser retry did not finish")
	}
	if len(failures) != 2 || <-failures != 1 || <-failures != 2 {
		t.Fatal("browser did not return through the normal queue for its second startup")
	}
}

func TestMutedTaskChecksProfileBeforeRoomAssignment(t *testing.T) {
	for _, test := range []struct {
		name, kind, outcome string
		wantAssign          bool
		wantPageClose       bool
		wantBrowserClose    bool
	}{
		{"lottery stop-close", "lottery", `{"id":1,"status":"failed","closeBrowser":true}`, false, true, true},
		{"red bag stop", "redBag", `{"id":1,"status":"failed"}`, false, false, false},
		{"red bag ignore", "redBag", `{"id":1,"status":"waiting"}`, true, true, false},
	} {
		t.Run(test.name, func(t *testing.T) {
			workspace := newWorkspace()
			workspace.token = "fixture-session"
			directory := t.TempDir()
			browser := newCollectionCookieTestContext(http.StatusOK,
				`{"status_code":0,"user":{"id_str":"7","user_ban_info":"{\"communication_ban\":94608000}"}}`)
			workspace.browsers.profiles = map[string]*browserProfile{
				directory: {browser: &managedBrowser{context: browser}},
			}
			ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
			defer cancel()
			var observed, reported, assigned bool
			workspace.client.Transport = matchResultTransport(func(request *http.Request) (*http.Response, error) {
				switch request.URL.Path {
				case "/api/manager/liveLotteryStatus":
					return matchResultResponse(`{"id":1,"status":"waiting","taskType":"` + test.kind + `"}`)
				case "/api/manager/liveAccountObserved":
					observed = true
					return matchResultResponse(`{}`)
				case "/api/manager/liveLotteryUpdate":
					var report struct {
						Status    string  `json:"status"`
						MutedDays float64 `json:"mutedDays"`
					}
					if err := json.NewDecoder(request.Body).Decode(&report); err != nil {
						t.Error(err)
						return nil, err
					}
					if !observed || reported || report.Status != "accountMuted" || report.MutedDays != 1095 {
						t.Errorf("unexpected mute report: %+v, account observed: %t", report, observed)
					}
					reported = true
					return matchResultResponse(test.outcome)
				case "/api/notifications/sounds/get":
					return matchResultResponse(`{}`)
				case "/api/manager/assignRoom":
					if !reported {
						t.Error("task requested a room before checking the mute")
					}
					assigned = true
					cancel()
					return matchResultResponse(`{"requestId":"1","status":"NO_MATCH"}`)
				default:
					t.Errorf("unexpected request: %s", request.URL.Path)
					return matchResultResponse(`null`)
				}
			})
			job := &workspaceLiveLottery{id: 1, cancel: cancel}
			workspace.liveLottery = map[int64]*workspaceLiveLottery{1: job}
			workspace.executeLiveLotteryTask(ctx, job, directory, workspace.token, 1, 1)
			if !reported || assigned != test.wantAssign || browser.page.closed != test.wantPageClose || browser.closed != test.wantBrowserClose {
				t.Fatalf("reported = %t, assigned = %t, page closed = %t, browser closed = %t", reported, assigned, browser.page.closed, browser.closed)
			}
		})
	}
}

func TestTaskConcurrencyBounds(t *testing.T) {
	for value, want := range map[float64]float64{0: 20, -8: 1, 12: 12, 1.5: 1.5, 201: 200} {
		if got := normalizeTaskConcurrency(value); got != want {
			t.Errorf("concurrency %v normalized to %v, want %v", value, got, want)
		}
	}
}

func TestLiveTaskQueueResizesAndCancelsPendingWindows(t *testing.T) {
	workspace := newWorkspace()
	workspace.token = "current-session"
	workspace.taskConcurrency = 2
	workspace.liveLottery = make(map[int64]*workspaceLiveLottery)
	started := make(chan int64, 5)
	for id := int64(1); id <= 5; id++ {
		job := &workspaceLiveLottery{id: id, cancel: func() {}, start: func() { started <- id }}
		workspace.liveLottery[id] = job
		workspace.liveLotteryPending = append(workspace.liveLotteryPending, job)
	}
	assertQueue := func(running int, pending ...int64) {
		t.Helper()
		got := make([]int64, 0, len(workspace.liveLotteryPending))
		for _, job := range workspace.liveLotteryPending {
			got = append(got, job.id)
		}
		if workspace.liveLotteryRunning != running || !slices.Equal(got, pending) {
			t.Fatalf("running %d, queued %v; want %d and %v", workspace.liveLotteryRunning, got, running, pending)
		}
	}
	readStarted := func() int64 {
		t.Helper()
		select {
		case id := <-started:
			return id
		case <-time.After(time.Second):
			t.Fatal("a window cleared to start did not start")
			return 0
		}
	}
	workspace.startQueuedLiveLotteryLocked()
	assertQueue(2, 3, 4, 5)
	if a, b := readStarted(), readStarted(); a+b != 3 || a == b {
		t.Fatalf("initial starts %d and %d, want windows 1 and 2", a, b)
	}
	response := workspace.withLiveAccountStatus(apiResponse{Code: 200, Data: json.RawMessage(`{"tasks":[{"id":1,"status":"waiting"},{"id":3,"status":"waiting"}]}`)}, workspace.token)
	var marked struct {
		Tasks []struct{ Queued bool }
	}
	if json.Unmarshal(response.Data, &marked) != nil || len(marked.Tasks) != 2 || marked.Tasks[0].Queued || !marked.Tasks[1].Queued {
		t.Fatalf("incorrect workbench queue marker: %s", response.Data)
	}
	workspace.taskConcurrency = 1
	workspace.startQueuedLiveLotteryLocked()
	assertQueue(2, 3, 4, 5)
	workspace.finishLiveLotteryLocked(workspace.liveLottery[1])
	assertQueue(1, 3, 4, 5)
	workspace.finishLiveLotteryLocked(workspace.liveLottery[2])
	assertQueue(1, 4, 5)
	if next := readStarted(); next != 3 {
		t.Fatalf("started window %d, want oldest queued window 3", next)
	}
	ctx, cancel := context.WithCancel(context.Background())
	workspace.liveLottery[4].cancel = cancel
	workspace.cancelLiveLotteryLocked(workspace.liveLottery[4])
	workspace.taskConcurrency = 3
	workspace.startQueuedLiveLotteryLocked()
	assertQueue(2)
	if next := readStarted(); next != 5 || workspace.liveLottery[4] != nil || ctx.Err() == nil {
		t.Fatalf("started window %d or retained cancelled window 4", next)
	}
}

func TestDetachAllLiveLotteryTasksCancelsJobsAndQueue(t *testing.T) {
	workspace := newWorkspace()
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	job := &workspaceLiveLottery{id: 1, cancel: cancel, start: func() {}}
	workspace.liveLottery = map[int64]*workspaceLiveLottery{job.id: job}
	workspace.liveLotteryPending = []*workspaceLiveLottery{job}

	jobs := workspace.detachLiveLotteryLocked()

	if len(jobs) != 1 || jobs[0] != job || ctx.Err() == nil {
		t.Fatalf("detached jobs = %#v, cancelled = %v", jobs, ctx.Err() != nil)
	}
	if job.start != nil || workspace.liveLottery != nil || workspace.liveLotteryPending != nil {
		t.Fatal("detaching live tasks left queued or restartable work")
	}
}

func TestCancellingAWindowWaitingToResumeReleasesItsQueueEntry(t *testing.T) {
	workspace := newWorkspace()
	workspace.taskConcurrency = 1
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	resting := &workspaceLiveLottery{id: 1, cancel: cancel, running: true}
	active := &workspaceLiveLottery{id: 2, cancel: func() {}, start: func() {}}
	workspace.liveLottery = map[int64]*workspaceLiveLottery{1: resting, 2: active}
	workspace.liveLotteryPending = []*workspaceLiveLottery{active}
	workspace.liveLotteryRunning = 1
	if !workspace.yieldLiveLotterySlot(resting) {
		t.Fatal("the resting window did not release its slot")
	}
	result := make(chan bool, 1)
	go func() { result <- workspace.requeueLiveLotterySlot(ctx, resting, false) }()
	for until := time.Now().Add(time.Second); ; {
		workspace.mu.Lock()
		if resting.start != nil {
			workspace.cancelLiveLotteryLocked(resting)
			workspace.mu.Unlock()
			break
		}
		workspace.mu.Unlock()
		if time.Now().After(until) {
			t.Fatal("the resting window did not join the queue")
		}
		time.Sleep(time.Millisecond)
	}
	select {
	case admitted := <-result:
		if admitted {
			t.Fatal("the cancelled window got a slot")
		}
	case <-time.After(time.Second):
		t.Fatal("the cancelled window was left waiting")
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if workspace.liveLottery[1] != nil || len(workspace.liveLotteryPending) != 0 || !active.running || workspace.liveLotteryRunning != 1 {
		t.Fatal("cancelling the queued window changed the active slot or left a queue entry")
	}
}
