package main

import "time"

type liveLotteryAccountUsage struct {
	Joined   int64 `json:"joined,omitempty"`
	Wins     int64 `json:"wins,omitempty"`
	ActiveMS int64 `json:"activeMs,omitempty"`
}

type liveLotteryKindUsage struct {
	liveLotteryAccountUsage
	RoundElapsedMS  int64 `json:"roundElapsedMs,omitempty"`
	RoundJoined     int64 `json:"roundJoined,omitempty"`
	RoundWins       int64 `json:"roundWins,omitempty"`
	ConsecutiveLoss int64 `json:"consecutiveLoss,omitempty"`
}

func (usage liveLotteryAccountUsage) stopReason(config map[string]any, baseline *liveLotteryAccountUsage) string {
	if baseline == nil {
		return bagAccountStopReason(config, usage.Joined, usage.ActiveMS, usage.Wins)
	}
	return bagAccountStopReason(config, usage.Joined-baseline.Joined, usage.ActiveMS-baseline.ActiveMS, usage.Wins-baseline.Wins)
}

func (usage *liveLotteryKindUsage) clearRound() {
	if usage != nil {
		usage.RoundElapsedMS, usage.RoundJoined, usage.RoundWins, usage.ConsecutiveLoss = 0, 0, 0, 0
	}
}

func liveLotteryElapsed(start, end time.Time) int64 {
	if start.IsZero() {
		return 0
	}
	return max(0, end.Sub(start).Milliseconds())
}

func (progress *liveLotteryProgress) otherKindUsage() *liveLotteryKindUsage {
	if progress.OtherKind == nil {
		progress.OtherKind = &liveLotteryKindUsage{}
	}
	return progress.OtherKind
}

func (progress *liveLotteryProgress) switchMainKind(previousKind string, now time.Time) {
	progress.creditFillTime(previousKind, now)
	var elapsed int64
	if progress.ResumeAt == nil {
		elapsed = liveLotteryElapsed(progress.RoundStarted, now)
	}
	previous := liveLotteryKindUsage{
		liveLotteryAccountUsage: liveLotteryAccountUsage{Joined: progress.Joined, Wins: progress.Wins, ActiveMS: progress.ActiveMS + elapsed},
		RoundElapsedMS:          progress.RoundElapsedMS + elapsed, RoundJoined: progress.RoundJoined,
		RoundWins: progress.RoundWins, ConsecutiveLoss: progress.ConsecutiveLoss,
	}
	next := progress.otherKindUsage()
	baseline := next.liveLotteryAccountUsage
	progress.Joined, progress.Wins, progress.ActiveMS = baseline.Joined, baseline.Wins, baseline.ActiveMS
	progress.RoundElapsedMS, progress.RoundJoined, progress.RoundWins = next.RoundElapsedMS, next.RoundJoined, next.RoundWins
	progress.ConsecutiveLoss, progress.RoundStarted = next.ConsecutiveLoss, now
	progress.AccountBaseline, progress.OtherKind = &baseline, &previous
}

// Credit the temporary worker only through the time it actually ran, before changing phases or type.
func (progress *liveLotteryProgress) creditFillTime(mainKind string, at time.Time) {
	fill := progress.Fill
	if fill == nil {
		return
	}
	at = progress.fillRunningThrough(at)
	start := fill.StartedAt
	if fill.AccountedAt != nil {
		start = *fill.AccountedAt
	}
	if !start.Before(at) {
		return
	}
	elapsed := liveLotteryElapsed(start, at)
	if fill.TaskType == mainKind {
		progress.ActiveMS += elapsed
	} else {
		progress.otherKindUsage().ActiveMS += elapsed
	}
	fill.AccountedAt = &at
}

func (progress *liveLotteryProgress) fillRunningThrough(at time.Time) time.Time {
	if progress.ResumeAt != nil && progress.ResumeAt.Before(at) {
		at = *progress.ResumeAt
	}
	return progress.Fill.runningThrough(at)
}

func (fill *liveLotteryRestProgress) accountUsageAt(at time.Time) liveLotteryAccountUsage {
	return liveLotteryAccountUsage{Joined: fill.Joined, Wins: fill.Wins, ActiveMS: fill.ActiveMS + liveLotteryElapsed(fill.StartedAt, at)}
}

func (fill *liveLotteryRestProgress) runningThrough(at time.Time) time.Time {
	if fill.BlockedAt != nil && fill.BlockedAt.Before(at) {
		return *fill.BlockedAt
	}
	return at
}

func (fill *liveLotteryRestProgress) switchKind(kind string, now time.Time) {
	through := fill.runningThrough(now)
	previous := liveLotteryKindUsage{
		liveLotteryAccountUsage: fill.accountUsageAt(through),
		RoundElapsedMS:          fill.RoundElapsedMS + liveLotteryElapsed(fill.RoundStarted, through), RoundJoined: fill.RoundJoined,
		RoundWins: fill.RoundWins, ConsecutiveLoss: fill.ConsecutiveLoss,
	}
	var next liveLotteryKindUsage
	if fill.OtherKind != nil {
		next = *fill.OtherKind
	}
	fill.Joined, fill.Wins, fill.ActiveMS = next.Joined, next.Wins, next.ActiveMS
	fill.RoundElapsedMS, fill.RoundJoined, fill.RoundWins = next.RoundElapsedMS, next.RoundJoined, next.RoundWins
	fill.ConsecutiveLoss = next.ConsecutiveLoss
	fill.OtherKind = &previous
	fill.TaskType, fill.StartedAt, fill.RoundStarted = kind, now, now
	fill.BlockedAt, fill.AccountedAt = nil, &now
}

func (fill *liveLotteryRestProgress) resume(now time.Time) {
	if fill.BlockedAt == nil {
		return
	}
	through := fill.runningThrough(now)
	fill.ActiveMS += liveLotteryElapsed(fill.StartedAt, through)
	fill.RoundElapsedMS += liveLotteryElapsed(fill.RoundStarted, through)
	fill.StartedAt, fill.RoundStarted = now, now
	fill.BlockedAt, fill.AccountedAt = nil, &now
}
