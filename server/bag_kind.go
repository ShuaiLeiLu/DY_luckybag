package main

import "time"

type localBagKindRun struct {
	Progress localBagRunProgress  `json:"progress"`
	Window   *localBagRoundWindow `json:"window,omitempty"`
}

type localBagPeerStart struct {
	Joined  int64 `json:"joined"`
	Wins    int   `json:"wins"`
	RunTime int64 `json:"runTimeMs"`
}

func localBagKind(config map[string]any) string {
	if taskTypeValue(config) == "redBag" {
		return "redBag"
	}
	return ""
}

func (window localBagRoundWindow) elapsed(now time.Time) int64 {
	if window.StartedAt.IsZero() {
		return window.ElapsedMs
	}
	return window.ElapsedMs + max(0, now.Sub(window.StartedAt).Milliseconds())
}

func (task *localBagTask) currentRound() localBagRoundWindow {
	if cycle := task.Progress.Cycle; cycle != nil {
		return cycle.localBagRoundWindow
	}
	if round := task.Progress.Round; round != nil {
		return *round
	}
	return localBagRoundWindow{StartedAt: task.StartedAt}
}

func (run *localBagRunProgress) usageForKind(kind string) localBagAccountUsage {
	var elapsed int64
	if run.Kind != kind {
		if run.Archive == nil || run.Archive.Progress.Kind != kind {
			return localBagAccountUsage{}
		}
		if window := run.Archive.Window; window != nil {
			elapsed = window.ElapsedMs
		}
		run = &run.Archive.Progress
	}
	return localBagAccountUsage{activities: run.Activities, joined: run.Joined, runTime: run.AccountRunTime + elapsed, spent: run.Spent}
}

func (run *localBagRunProgress) resetAccountBaseline(elapsed int64, peer localBagAccountUsage) {
	run.AccountRunTimeStart = run.AccountRunTime + elapsed
	run.AccountJoinedStart = run.Joined
	run.AccountActivityStart = len(run.Activities)
	run.PeerStart = nil
	if peer.joined != 0 || peer.runTime != 0 || len(peer.activities) != 0 {
		run.PeerStart = &localBagPeerStart{Joined: peer.joined, Wins: localBagWinCount(peer.activities), RunTime: peer.runTime}
	}
}

func (run *localBagRunProgress) closeArchivedRound() {
	if prior := run.Archive; prior != nil && prior.Window != nil {
		prior.Progress.AccountRunTime += prior.Window.ElapsedMs
		prior.Window = nil
	}
}

func (run *localBagRunProgress) switchKind(kind string, active *localBagRoundWindow, now time.Time) localBagRoundWindow {
	previous := run.Archive
	run.Archive = nil
	if active != nil {
		attemptStart := max(active.ActivityStart, active.MatchStart)
		if last := len(run.Activities) - 1; last >= attemptStart {
			settleTestBagActivity(&run.Activities[last], last-attemptStart+1)
		}
		run.skipPendingActivity(active.ActivityStart)
		active.ElapsedMs, active.StartedAt = active.elapsed(now), time.Time{}
	}
	archive := &localBagKindRun{Progress: *run, Window: active}
	var window localBagRoundWindow
	if previous == nil {
		namespace := kind
		if namespace == "" {
			namespace = "lottery"
		}
		*run = localBagRunProgress{Kind: kind, Activities: []localBagActivity{}, Namespace: namespace}
	} else {
		*run = previous.Progress
	}
	if previous != nil && previous.Window != nil {
		window = *previous.Window
		window.StartedAt = now
	} else {
		window = run.beginRound(now)
	}
	run.Archive = archive
	run.resetAccountBaseline(window.ElapsedMs, localBagAccountUsage{})
	return window
}

func (task *localBagTask) switchMainKind(kind string, now time.Time) {
	progress := &task.Progress
	if progress.Kind == kind {
		return
	}
	cycle := progress.Cycle
	var active *localBagRoundWindow
	if cycle == nil || cycle.ResumeAt == nil {
		window := task.currentRound()
		active = &window
	}
	window := progress.switchKind(kind, active, now)
	var peer localBagAccountUsage
	if fill := progress.Fill; fill != nil {
		peer = fill.usageForKind(kind)
		if cycle != nil && cycle.Filling && cycle.ResumeAt != nil && fill.Kind == kind {
			through := now
			if cycle.ResumeAt.Before(through) {
				through = *cycle.ResumeAt
			}
			peer.runTime += fill.localBagRoundWindow.elapsed(through)
		}
	}
	progress.resetAccountBaseline(window.ElapsedMs, peer)
	if cycle == nil {
		progress.Round = &window
	} else if active != nil {
		cycle.localBagRoundWindow = window
	}
}

func settleTestBagActivity(activity *localBagActivity, number int) bool {
	if activity.Stage != "joined" {
		return false
	}
	activity.Stage = "lost"
	if number%2 == 1 {
		activity.Stage, activity.Prize = "won", "测试奖品"
	}
	return true
}
