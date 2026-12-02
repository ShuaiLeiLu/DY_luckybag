package main

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"sync/atomic"
	"testing"
	"time"
)

func TestBrowserTaskUsesCurrentScheduleDeadline(t *testing.T) {
	start := time.Date(2026, 11, 25, 12, 0, 0, 0, time.UTC)
	initial := start.Add(time.Minute)
	extended := start.Add(3 * time.Minute)
	shortened := start.Add(30 * time.Second)
	activityEnd := start.Add(2 * time.Minute)
	prepared, err := json.Marshal(liveLotteryTaskState{ScheduleDeadline: &initial})
	if err != nil {
		t.Fatal(err)
	}

	var current *time.Time
	room := taskRoom{scheduleDeadline: func() *time.Time { return current }}
	deadline := room.browserTaskDeadline(apiResponse{Data: prepared})
	if got := deadline(activityEnd); !got.Equal(initial) {
		t.Fatalf("preparation fallback = %s, want %s", got, initial)
	}
	current = &extended
	if got := deadline(activityEnd); !got.Equal(activityEnd) {
		t.Fatalf("extended deadline = %s, want activity cutoff %s", got, activityEnd)
	}
	current = &shortened
	if got := deadline(activityEnd); !got.Equal(shortened) {
		t.Fatalf("shortened deadline = %s, want %s", got, shortened)
	}
}

type scheduleEditTransport struct {
	initial, updated time.Time
	saved            atomic.Bool
	stoppedRun       string
	beforeDispatch   func()
}

func (transport *scheduleEditTransport) RoundTrip(r *http.Request) (*http.Response, error) {
	response := apiResponse{Code: 200, Data: json.RawMessage("[]")}
	header := make(http.Header)
	switch r.URL.Path {
	case "/api/taskSchedules/save", "/api/taskSchedules/setEnabled", "/api/taskSchedules/remove":
		transport.saved.Store(true)
		if transport.stoppedRun != "" {
			header.Set("X-Zhisuan-Stopped-Schedule-Run", transport.stoppedRun)
		}
	case "/api/taskSchedules/liveDispatch":
		active := transport.initial
		if transport.saved.Load() {
			active = transport.updated
		}
		tasks := []scheduledBrowserTask{
			{liveLotteryRunMember: liveLotteryRunMember{ID: 1, WindowID: 1, TemplateID: 1, ScheduleDeadline: &active}, ProfileID: "00000000-0000-0000-0000-000000000001", Status: "joined"},
			{liveLotteryRunMember: liveLotteryRunMember{ID: 2, WindowID: 2, TemplateID: 2, ScheduleDeadline: &transport.initial}, ProfileID: "00000000-0000-0000-0000-000000000002", Status: "joined"},
		}
		data, err := json.Marshal(tasks)
		if err != nil {
			return nil, err
		}
		response.Data = data
		if transport.beforeDispatch != nil {
			transport.beforeDispatch()
		}
	default:
		return nil, fmt.Errorf("unexpected schedule test route: %s", r.URL.Path)
	}
	body, err := json.Marshal(response)
	if err != nil {
		return nil, err
	}
	return &http.Response{StatusCode: response.Code, Header: header, Body: io.NopCloser(bytes.NewReader(body))}, nil
}

func TestScheduleMutationWaitsForStoppedRunOnly(t *testing.T) {
	for _, action := range []string{"saveTaskSchedule", "setTaskScheduleEnabled", "removeTaskSchedule"} {
		t.Run(action, func(t *testing.T) {
			workspace := newWorkspace()
			workspace.client.Transport = &scheduleEditTransport{stoppedRun: "10"}
			workspace.token = "fixture-session"
			workspace.liveScheduleChanged = make(chan struct{}, 1)
			ctx, cancel := context.WithTimeout(context.Background(), time.Second)
			defer cancel()
			oldCtx, stopOld := context.WithCancel(ctx)
			secondCtx, stopSecond := context.WithCancel(ctx)
			otherCtx, stopOther := context.WithCancel(ctx)
			queuedCtx, stopQueued := context.WithCancel(ctx)
			old := &workspaceLiveLottery{id: 1, scheduled: true, scheduleID: 2, scheduleRunID: 10, started: true, cancel: stopOld}
			second := &workspaceLiveLottery{id: 2, scheduled: true, scheduleID: 2, scheduleRunID: 10, started: true, cancel: stopSecond}
			other := &workspaceLiveLottery{id: 3, scheduled: true, scheduleID: 2, scheduleRunID: 11, started: true, cancel: stopOther}
			queued := &workspaceLiveLottery{id: 4, scheduled: true, scheduleID: 2, scheduleRunID: 10, start: func() {}, cancel: stopQueued}
			workspace.liveLottery = map[int64]*workspaceLiveLottery{1: old, 2: second, 3: other, 4: queued}
			workspace.liveLotteryPending = []*workspaceLiveLottery{queued}
			result := make(chan apiResponse, 1)
			go func() {
				result <- workspace.request(ctx, http.MethodPost, workspaceRoutes[action], "application/json", bytes.NewBufferString("{}"), time.Second)
			}()
			for _, worker := range []context.Context{oldCtx, secondCtx, queuedCtx} {
				select {
				case <-worker.Done():
					if ctx.Err() != nil {
						t.Fatal("target worker was not stopped")
					}
				case reply := <-result:
					t.Fatalf("mutation returned before cancellation: %d", reply.Code)
				}
			}
			workspace.mu.Lock()
			workspace.finishLiveLotteryLocked(old)
			workspace.mu.Unlock()
			select {
			case reply := <-result:
				t.Fatalf("mutation returned before the second worker cleaned up: %d", reply.Code)
			default:
			}
			workspace.mu.Lock()
			workspace.finishLiveLotteryLocked(second)
			workspace.mu.Unlock()
			if reply := <-result; reply.Code != 200 || otherCtx.Err() != nil {
				t.Fatalf("mutation response %d, unrelated run context %v", reply.Code, otherCtx.Err())
			}
		})
	}
}

func TestScheduleMutationDiscardsInFlightDispatch(t *testing.T) {
	workspace := newWorkspace()
	workspace.token = "fixture-session"
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	start := time.Now()
	updated := start.Add(time.Minute)
	started := make(chan struct{})
	release := make(chan struct{})
	transport := &scheduleEditTransport{initial: start, updated: updated, beforeDispatch: func() {
		close(started)
		select {
		case <-release:
		case <-ctx.Done():
		}
	}}
	workspace.client.Transport = transport
	job := &workspaceLiveLottery{scheduled: true}
	job.scheduleDeadline.Store(&updated)
	workspace.liveLottery = map[int64]*workspaceLiveLottery{1: job}
	dispatched := make(chan struct{})
	go func() {
		workspace.dispatchLiveSchedules(ctx, workspace.token)
		close(dispatched)
	}()
	select {
	case <-started:
	case <-ctx.Done():
		t.Fatal("dispatch did not start")
	}
	reply := workspace.request(ctx, http.MethodPost, workspaceRoutes["saveTaskSchedule"], "application/json", bytes.NewBufferString("{}"), time.Second)
	if reply.Code != 200 {
		t.Fatalf("schedule save returned %d", reply.Code)
	}
	close(release)
	<-dispatched
	if got := job.scheduleDeadline.Load(); got == nil || !got.Equal(updated) || ctx.Err() != nil {
		t.Fatalf("old dispatch changed the schedule deadline: %v", got)
	}
}

func TestDisableOrRemoveScheduleWakesDispatch(t *testing.T) {
	for _, action := range []string{"setTaskScheduleEnabled", "removeTaskSchedule"} {
		t.Run(action, func(t *testing.T) {
			workspace := newWorkspace()
			workspace.client.Transport = &scheduleEditTransport{}
			workspace.token = "fixture-session"
			workspace.liveScheduleChanged = make(chan struct{}, 1)
			reply := workspace.request(context.Background(), http.MethodPost, workspaceRoutes[action], "application/json", bytes.NewBufferString("{}"), time.Second)
			if reply.Code != 200 {
				t.Fatalf("schedule edit result: %+v", reply)
			}
			select {
			case <-workspace.liveScheduleChanged:
			default:
				t.Fatal("successful edit did not wake schedule dispatch")
			}
		})
	}
}

func TestSaveTaskScheduleWakesActiveDispatch(t *testing.T) {
	start := time.Date(2026, 11, 25, 12, 0, 0, 0, time.UTC)
	transport := &scheduleEditTransport{initial: start, updated: start.Add(2 * time.Minute)}
	workspace := newWorkspace()
	workspace.client.Transport = transport
	workspace.token = "fixture-session"
	job, other := &workspaceLiveLottery{scheduled: true}, &workspaceLiveLottery{scheduled: true}
	workspace.liveLottery = map[int64]*workspaceLiveLottery{1: job, 2: other}
	workspace.mu.Lock()
	workspace.startLiveScheduleDispatchLocked(workspace.token)
	workspace.mu.Unlock()
	t.Cleanup(func() {
		workspace.mu.Lock()
		defer workspace.mu.Unlock()
		workspace.clearLiveScheduleDispatchLocked()
	})
	waitForDeadline := func(task *workspaceLiveLottery, want time.Time) {
		t.Helper()
		ticker := time.NewTicker(10 * time.Millisecond)
		defer ticker.Stop()
		timer := time.NewTimer(time.Second)
		defer timer.Stop()
		for {
			if got := task.scheduleDeadline.Load(); got != nil && got.Equal(want) {
				return
			}
			select {
			case <-ticker.C:
			case <-timer.C:
				t.Fatalf("deadline %v did not reach the worker ahead of its periodic poll", want)
			}
		}
	}
	waitForDeadline(job, transport.initial)
	reply := workspace.request(context.Background(), http.MethodPost, workspaceRoutes["saveTaskSchedule"], "application/json", bytes.NewBufferString("{}"), time.Second)
	if reply.Code != 200 {
		t.Fatalf("schedule save result: %+v", reply)
	}
	waitForDeadline(job, transport.updated)
	if got := other.scheduleDeadline.Load(); got == nil || !got.Equal(transport.initial) {
		t.Fatalf("save changed deadline of another schedule: %v", got)
	}
}
