package main

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

type scheduleHandoffTransport struct {
	replaced     atomic.Bool
	otherStarted atomic.Bool
	oldStarted   chan struct{}
	oldStopped   chan struct{}
	oldRelease   chan struct{}
	started      chan int64
}

func (transport *scheduleHandoffTransport) RoundTrip(request *http.Request) (*http.Response, error) {
	reply := apiResponse{Code: http.StatusOK}
	switch request.URL.Path {
	case "/api/taskSchedules/liveDispatch":
		type assignment struct {
			ID         int64  `json:"id"`
			ScheduleID int64  `json:"scheduleId"`
			WindowID   int64  `json:"windowId"`
			TemplateID int64  `json:"templateId"`
			ProfileID  string `json:"profileId"`
			Status     string `json:"status"`
		}
		tasks := []assignment{{1, 10, 100, 200, "00000000-0000-0000-0000-000000000001", "waiting"}}
		if transport.replaced.Load() {
			tasks = []assignment{{2, 10, 101, 201, "00000000-0000-0000-0000-000000000002", "waiting"}}
			if !transport.otherStarted.Load() {
				tasks = append(tasks, assignment{3, 11, 102, 202, "00000000-0000-0000-0000-000000000003", "waiting"})
			}
		}
		reply.Data, _ = json.Marshal(tasks)
	case "/api/manager/liveLotteryStatus":
		var task struct{ ID int64 }
		if err := json.NewDecoder(request.Body).Decode(&task); err != nil {
			return nil, err
		}
		if task.ID == 1 {
			close(transport.oldStarted)
			<-request.Context().Done()
			close(transport.oldStopped)
			<-transport.oldRelease
		} else {
			if task.ID == 3 {
				transport.otherStarted.Store(true)
			}
			transport.started <- task.ID
		}
		reply.Code = http.StatusNotFound
	default:
		return nil, fmt.Errorf("unexpected route %s", request.URL.Path)
	}
	body, err := json.Marshal(reply)
	if err != nil {
		return nil, err
	}
	return &http.Response{StatusCode: reply.Code, Body: io.NopCloser(bytes.NewReader(body))}, nil
}

func TestScheduleReplacementWaitsForOldWorkerCleanup(t *testing.T) {
	transport := &scheduleHandoffTransport{
		oldStarted: make(chan struct{}),
		oldStopped: make(chan struct{}),
		oldRelease: make(chan struct{}),
		started:    make(chan int64, 4),
	}
	workspace := newWorkspace()
	workspace.client.Transport = transport
	workspace.token = "isolated-schedule-handoff"
	workspace.liveScheduleChanged = make(chan struct{}, 1)
	release := sync.OnceFunc(func() { close(transport.oldRelease) })
	t.Cleanup(func() {
		workspace.mu.Lock()
		for _, job := range workspace.liveLottery {
			job.cancel()
		}
		workspace.mu.Unlock()
		release()
	})
	wait := func(signal <-chan struct{}, description string) {
		t.Helper()
		select {
		case <-signal:
		case <-time.After(time.Second):
			t.Fatalf("missing %s", description)
		}
	}
	nextStart := func() int64 {
		t.Helper()
		select {
		case id := <-transport.started:
			return id
		case <-time.After(time.Second):
			t.Fatal("no scheduled window started")
			return 0
		}
	}

	workspace.dispatchLiveSchedules(context.Background(), workspace.token)
	wait(transport.oldStarted, "original scheduled worker")
	transport.replaced.Store(true)
	workspace.dispatchLiveSchedules(context.Background(), workspace.token)
	wait(transport.oldStopped, "original worker cancellation")
	if id := nextStart(); id != 3 {
		t.Fatalf("replacement window %d started before prior run stopped", id)
	}
	select {
	case id := <-transport.started:
		t.Fatalf("window %d started before prior run stopped", id)
	case <-time.After(100 * time.Millisecond):
	}

	release()
	wait(workspace.liveScheduleChanged, "dispatch wake after cleanup")
	deadline := time.Now().Add(time.Second)
	for {
		workspace.mu.Lock()
		cleaned := workspace.liveLottery[1] == nil
		workspace.mu.Unlock()
		if cleaned {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("old scheduled worker did not finish")
		}
		time.Sleep(time.Millisecond)
	}
	workspace.dispatchLiveSchedules(context.Background(), workspace.token)
	if id := nextStart(); id != 2 {
		t.Fatalf("window %d started after cleanup, want replacement 2", id)
	}
}

func TestScheduledWorkerWaitingToResumeKeepsItsCleanupBarrier(t *testing.T) {
	workspace := newWorkspace()
	workspace.liveScheduleChanged = make(chan struct{}, 1)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	job := &workspaceLiveLottery{
		id: 1, scheduled: true, scheduleID: 10, scheduleStopping: true,
		started: true, start: func() {}, cancel: cancel,
	}
	workspace.liveLottery = map[int64]*workspaceLiveLottery{job.id: job}
	workspace.liveLotteryPending = []*workspaceLiveLottery{job}
	workspace.cancelLiveLotteryLocked(job)
	if ctx.Err() == nil || len(workspace.liveLotteryPending) != 0 || workspace.liveLottery[job.id] != job {
		t.Fatal("cancelled resuming worker must keep the handoff barrier until cleanup")
	}
	workspace.finishLiveLotteryLocked(job)
	if len(workspace.liveLottery) != 0 || len(workspace.liveScheduleChanged) != 1 {
		t.Fatal("worker cleanup must remove the barrier and resume dispatch")
	}
}
