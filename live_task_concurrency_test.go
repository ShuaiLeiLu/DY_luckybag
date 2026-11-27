package main

import (
	"context"
	"encoding/json"
	"slices"
	"testing"
	"time"
)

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
