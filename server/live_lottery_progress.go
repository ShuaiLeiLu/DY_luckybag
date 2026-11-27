package main

import (
	"maps"
	"time"
)

func liveActivitySpendLimit(config map[string]any, kind string, total, round int64) string {
	totalKey, roundKey := "spendDiamondLimit", "cycleLargeSpendDiamondLimit"
	if kind == "redBag" {
		totalKey, roundKey = "redBagSpendDiamondLimit", "cycleRedBagSpendDiamondLimit"
	} else if resolveBagPlan(config).Scope == "freeOnly" {
		return ""
	}
	for _, limit := range []struct {
		key, reason string
		used        int64
	}{
		{totalKey, "diamondBudget", total},
		{roundKey, "roundDiamondBudget", round},
	} {
		setting, _ := config[limit.key].(map[string]any)
		if bagJSONTruthy(setting["enabled"]) {
			cap, ok := optionalBagRangeNumber(setting["value"])
			if !ok || float64(limit.used)+1 > cap {
				return limit.reason
			}
		}
	}
	return ""
}

type liveLotteryProgress struct {
	Joined                       int64                    `json:"joined"`
	Wins                         int64                    `json:"wins"`
	Rounds                       int64                    `json:"rounds"`
	RoundJoined                  int64                    `json:"roundJoined"`
	RoundWins                    int64                    `json:"roundWins"`
	DiamondBudgetUsed            int64                    `json:"diamondBudgetUsed,omitempty"`
	RoundDiamondBudgetUsed       int64                    `json:"roundDiamondBudgetUsed,omitempty"`
	RedBagDiamondBudgetUsed      int64                    `json:"redBagDiamondBudgetUsed,omitempty"`
	RoundRedBagDiamondBudgetUsed int64                    `json:"roundRedBagDiamondBudgetUsed,omitempty"`
	BagRound                     *bagRoundState           `json:"bagRound,omitempty"`
	ConsecutiveLoss              int64                    `json:"consecutiveLoss"`
	ActiveMS                     int64                    `json:"activeMs"`
	RoundStarted                 time.Time                `json:"roundStarted"`
	RoundElapsedMS               int64                    `json:"roundElapsedMs,omitempty"`
	AccountBaseline              *liveLotteryAccountUsage `json:"accountBaseline,omitempty"`
	OtherKind                    *liveLotteryKindUsage    `json:"otherKind,omitempty"`
	ResumeAt                     *time.Time               `json:"resumeAt,omitempty"`
	RestCloseBrowser             bool                     `json:"restCloseBrowser,omitempty"`
	AfterDrawUntil               *time.Time               `json:"afterDrawUntil,omitempty"`
	RestStartedAt                *time.Time               `json:"restStartedAt,omitempty"`
	TemplateRevision             int64                    `json:"templateRevision,omitempty"`
	JoinLimitAfterNext           bool                     `json:"joinLimitAfterNext,omitempty"`
	LastResult                   string                   `json:"lastResult,omitempty"`
	MatchMessage                 string                   `json:"matchMessage,omitempty"`
	Reason                       string                   `json:"reason,omitempty"`
	Fill                         *liveLotteryRestProgress `json:"fill,omitempty"`
	LastFill                     *liveLotteryRestTotals   `json:"lastFill,omitempty"`
	TemporaryJoined              int64                    `json:"temporaryJoined,omitempty"`
	TemporaryWins                int64                    `json:"temporaryWins,omitempty"`
}

type liveLotteryRestProgress struct {
	TaskType                     string                `json:"taskType"`
	TemplateName                 string                `json:"templateName"`
	StartedAt                    time.Time             `json:"startedAt"`
	RoundStarted                 time.Time             `json:"roundStarted"`
	BlockedAt                    *time.Time            `json:"blockedAt,omitempty"`
	RoundRevision                int64                 `json:"roundRevision,omitempty"`
	AccountedAt                  *time.Time            `json:"accountedAt,omitempty"`
	Joined                       int64                 `json:"joined"`
	Wins                         int64                 `json:"wins"`
	ActiveMS                     int64                 `json:"activeMs,omitempty"`
	RoundElapsedMS               int64                 `json:"roundElapsedMs,omitempty"`
	RoundJoined                  int64                 `json:"roundJoined"`
	RoundWins                    int64                 `json:"roundWins"`
	RoundDiamondBudgetUsed       int64                 `json:"roundDiamondBudgetUsed,omitempty"`
	RoundRedBagDiamondBudgetUsed int64                 `json:"roundRedBagDiamondBudgetUsed,omitempty"`
	BagRound                     *bagRoundState        `json:"bagRound,omitempty"`
	ConsecutiveLoss              int64                 `json:"consecutiveLoss"`
	OtherKind                    *liveLotteryKindUsage `json:"otherKind,omitempty"`
}

func (progress *liveLotteryProgress) waitingAfterDraw(now time.Time) bool {
	return progress != nil && progress.AfterDrawUntil != nil && now.Before(*progress.AfterDrawUntil)
}

type liveLotteryRestTotals struct {
	TaskType  string                   `json:"taskType"`
	Current   liveLotteryAccountUsage  `json:"current"`
	OtherKind *liveLotteryAccountUsage `json:"otherKind,omitempty"`
}

func (progress *liveLotteryProgress) spendBudget(kind string, temporary bool) (total, round *int64) {
	if kind == "redBag" {
		round = &progress.RoundRedBagDiamondBudgetUsed
		if temporary {
			round = &progress.Fill.RoundRedBagDiamondBudgetUsed
		}
		return &progress.RedBagDiamondBudgetUsed, round
	}
	round = &progress.RoundDiamondBudgetUsed
	if temporary {
		round = &progress.Fill.RoundDiamondBudgetUsed
	}
	return &progress.DiamondBudgetUsed, round
}

func liveCostOnly(kind string, config map[string]any) bool {
	if kind == "redBag" {
		return redBagCostOnly(config)
	}
	return resolveBagPlan(config).Scope == "fansClubOnly"
}

func (progress *liveLotteryProgress) confirmParticipation(mainKind string) {
	if fill := progress.Fill; fill != nil {
		fill.Joined++
		fill.RoundJoined++
		progress.TemporaryJoined++
		if fill.TaskType == mainKind {
			progress.Joined++
		} else {
			progress.otherKindUsage().Joined++
		}
		return
	}
	progress.Joined++
	progress.RoundJoined++
}

func (progress *liveLotteryProgress) settle(mainKind, result string) {
	progress.LastResult = result
	if fill := progress.Fill; fill != nil {
		switch result {
		case "won":
			fill.Wins++
			fill.RoundWins++
			fill.ConsecutiveLoss = 0
			progress.TemporaryWins++
			if fill.TaskType == mainKind {
				progress.Wins++
			} else {
				progress.otherKindUsage().Wins++
			}
		case "lost":
			fill.ConsecutiveLoss++
		}
		return
	}
	switch result {
	case "won":
		progress.Wins++
		progress.RoundWins++
		progress.ConsecutiveLoss = 0
	case "lost":
		progress.ConsecutiveLoss++
	}
}

// advance is called between attempts, so an activity already entered can record its own outcome.
func (progress *liveLotteryProgress) advance(config map[string]any, kind string, now time.Time) (ready, completed bool) {
	if progress.ResumeAt != nil {
		if now.Before(*progress.ResumeAt) {
			return false, false
		}
		progress.ResumeAt = nil
		progress.RestCloseBrowser = false
		progress.RestStartedAt = nil
		progress.RoundStarted = now
		progress.Reason = ""
	}
	elapsed := liveLotteryElapsed(progress.RoundStarted, now)
	roundElapsed := progress.RoundElapsedMS + elapsed
	usage := liveLotteryAccountUsage{Joined: progress.Joined, Wins: progress.Wins, ActiveMS: progress.ActiveMS + elapsed}
	accountLimits := config
	if progress.JoinLimitAfterNext {
		accountLimits = maps.Clone(config)
		delete(accountLimits, "participationCount")
	}
	if reason := usage.stopReason(accountLimits, progress.AccountBaseline); reason != "" {
		progress.Reason = reason
		progress.ActiveMS += elapsed
		return false, true
	}
	total, round := progress.spendBudget(kind, false)
	spendLimit := liveActivitySpendLimit(config, kind, *total, *round)
	var reason string
	if liveCostOnly(kind, config) {
		reason = spendLimit
	}
	if reason == "diamondBudget" {
		progress.Reason = reason
		progress.ActiveMS += elapsed
		return false, true
	}
	if reason == "" {
		reason = liveRoundStopReason(config, kind, roundElapsed, progress.RoundJoined, progress.RoundWins, progress.ConsecutiveLoss, &progress.BagRound, spendLimit != "")
	}
	if reason == "" {
		return true, false
	}
	progress.ActiveMS += elapsed
	progress.Rounds++
	progress.Reason = reason
	if _, ok := config["cycleCount"].(map[string]any); !ok {
		return false, true
	}
	if bagSpendLimitReached(config["cycleCount"], float64(progress.Rounds)) {
		progress.Reason = "cycleCount"
		return false, true
	}
	rest := localBagRestDuration(config, reason)
	progress.RestCloseBrowser = rest > 0 && bagJSONNumber(legacySetting(config, "cycleRestType")["value"]) == 2
	if rest > 0 {
		progress.RestStartedAt = &now
	}
	if rest == 0 && progress.RoundJoined == 0 && roundElapsed < 3000 {
		rest = 3 * time.Second
	}
	resume := now.Add(rest)
	progress.ResumeAt = &resume
	progress.RoundJoined = 0
	progress.RoundWins = 0
	progress.RoundDiamondBudgetUsed = 0
	progress.RoundRedBagDiamondBudgetUsed = 0
	progress.BagRound = nil
	progress.ConsecutiveLoss = 0
	progress.RoundElapsedMS = 0
	progress.OtherKind.clearRound()
	return false, false
}

func liveRoundStopReason(config map[string]any, kind string, elapsed, joined, wins, consecutiveLoss int64, round **bagRoundState, paidBlocked bool) string {
	var reason string
	if kind == "redBag" {
		reason = redBagRoundLimit(config, elapsed, joined)
	} else {
		plan := resolveBagPlan(config)
		if plan.Scope == "all" || *round != nil {
			if *round == nil {
				state := newBagRound()
				*round = &state
			}
			if plan.Scope == "all" && paidBlocked {
				plan.PaidChecked = false
			}
			result := evaluateBagRound(plan, **round, elapsed, joined)
			**round = result.State
			if result.Round.Finished && result.Round.Reason != nil {
				reason = *result.Round.Reason
			}
		} else {
			reason = bagRoundLimit(plan, plan.Scope == "fansClubOnly", elapsed, joined)
		}
	}
	if reason != "" {
		return reason
	}
	return bagOutcomeStopReason(config, wins, consecutiveLoss)
}

func (progress *liveLotteryProgress) advanceFill(template *localBagRestTemplate, now time.Time) bool {
	if progress.ResumeAt == nil || !now.Before(*progress.ResumeAt) {
		return false
	}
	return progress.advanceCurrentFill(template, now)
}

func (progress *liveLotteryProgress) advanceCurrentFill(template *localBagRestTemplate, now time.Time) bool {
	if template == nil {
		return false
	}
	fillConfig, err := decodeLocalBagConfig(template.Config)
	if err != nil {
		return false
	}
	if progress.Fill == nil {
		progress.beginFill(taskTypeValue(fillConfig), template.Name, now)
	}
	fill := progress.Fill
	if fill.BlockedAt != nil {
		return false
	}
	total, round := progress.spendBudget(fill.TaskType, true)
	spendLimit := liveActivitySpendLimit(fillConfig, fill.TaskType, *total, *round)
	// The account total can stop club-only matching. Per-round spend is checked when preparing a charge.
	if fill.TaskType != "redBag" && spendLimit == "diamondBudget" && liveCostOnly(fill.TaskType, fillConfig) {
		fill.BlockedAt = &now
		return false
	}
	if liveRoundStopReason(fillConfig, fill.TaskType, fill.RoundElapsedMS+liveLotteryElapsed(fill.RoundStarted, now), fill.RoundJoined, fill.RoundWins, fill.ConsecutiveLoss, &fill.BagRound, spendLimit != "") != "" {
		fill.RoundStarted = now
		fill.RoundJoined, fill.RoundWins, fill.ConsecutiveLoss = 0, 0, 0
		fill.RoundElapsedMS = 0
		fill.RoundDiamondBudgetUsed = 0
		fill.RoundRedBagDiamondBudgetUsed = 0
		fill.BagRound = nil
		fill.OtherKind.clearRound()
		spendLimit := liveActivitySpendLimit(fillConfig, fill.TaskType, *total, 0)
		if liveRoundStopReason(fillConfig, fill.TaskType, 0, 0, 0, 0, &fill.BagRound, spendLimit != "") != "" {
			fill.BlockedAt = &now
			return false
		}
		fill.RoundRevision++
	}
	return true
}

func (progress *liveLotteryProgress) closeFill(mainKind string, at time.Time) {
	fill := progress.Fill
	if fill == nil {
		return
	}
	at = progress.fillRunningThrough(at)
	progress.creditFillTime(mainKind, at)
	last := liveLotteryRestTotals{TaskType: fill.TaskType, Current: fill.accountUsageAt(at)}
	if fill.OtherKind != nil {
		other := fill.OtherKind.liveLotteryAccountUsage
		last.OtherKind = &other
	}
	progress.LastFill = &last
	progress.Fill = nil
}

func (progress *liveLotteryProgress) beginFill(kind, name string, at time.Time) {
	fill := liveLotteryRestProgress{TaskType: kind, TemplateName: name, StartedAt: at, RoundStarted: at}
	if last := progress.LastFill; last != nil {
		current, other := &last.Current, last.OtherKind
		if last.TaskType != kind {
			current, other = other, current
		}
		if current != nil {
			fill.Joined, fill.Wins, fill.ActiveMS = current.Joined, current.Wins, current.ActiveMS
		}
		if other != nil {
			fill.OtherKind = &liveLotteryKindUsage{liveLotteryAccountUsage: *other}
		}
		progress.LastFill = nil
	}
	progress.Fill = &fill
}
