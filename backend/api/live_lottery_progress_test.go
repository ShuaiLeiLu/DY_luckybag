package main

import (
	"testing"
	"time"
)

func TestAfterDrawConfigUsesPendingChangeForCurrentPhase(t *testing.T) {
	currentRound, previousRound := int64(3), int64(2)
	resumeAt := time.Now().Add(time.Minute)
	progress := liveLotteryProgress{Rounds: currentRound, ResumeAt: &resumeAt, Fill: &liveLotteryRestProgress{}}
	main := map[string]any{"phase": "main"}
	mainChange := liveLotteryTemplateChange{Template: localBagRestTemplate{Config: []byte(`{"phase":"next main"}`)}}
	restChange := liveLotteryTemplateChange{
		Template:  localBagRestTemplate{Config: []byte(`{"phase":"next rest"}`)},
		RestCycle: &currentRound,
	}
	staleChange := restChange
	staleChange.RestCycle = &previousRound
	rest := &localBagRestTemplate{Config: []byte(`{"phase":"rest"}`)}
	for _, test := range []struct {
		label    string
		progress *liveLotteryProgress
		pending  []liveLotteryTemplateChange
		want     string
	}{
		{"main ignores rest changes", nil, []liveLotteryTemplateChange{restChange}, "main"},
		{"main uses pending main change", nil, []liveLotteryTemplateChange{mainChange, restChange}, "next main"},
		{"rest ignores main and previous round changes", &progress, []liveLotteryTemplateChange{mainChange, staleChange}, "rest"},
		{"rest uses pending change for current round", &progress, []liveLotteryTemplateChange{restChange, mainChange}, "next rest"},
	} {
		t.Run(test.label, func(t *testing.T) {
			task := liveLotteryTask{Progress: test.progress, restTemplate: rest, pendingSync: test.pending}
			config, err := task.afterDrawConfig(main)
			if err != nil || config["phase"] != test.want {
				t.Fatalf("afterDrawConfig = %v, %v, want phase %q", config, err, test.want)
			}
		})
	}
}

func TestRoundRestClosesBrowserOnlyForCloseAndRest(t *testing.T) {
	at := time.Date(2026, 11, 25, 10, 0, 0, 0, time.UTC)
	config := map[string]any{
		"lotteryBagScope":             map[string]any{"value": "freeOnly"},
		"cycleParticipationCount":     map[string]any{"enabled": true, "free": 1.0},
		"cycleParticipationCountRest": map[string]any{"enabled": true, "value": 0.1},
		"cycleCount":                  map[string]any{"enabled": true, "value": 3.0},
	}
	for _, mode := range []float64{1, 2, 3} {
		config["cycleRestType"] = map[string]any{"value": mode}
		progress := liveLotteryProgress{Joined: 1, RoundJoined: 1, RoundStarted: at.Add(-time.Second)}
		ready, completed := progress.advance(config, "lottery", at)
		if ready || completed || progress.ResumeAt == nil || !progress.ResumeAt.Equal(at.Add(6*time.Second)) || progress.RestCloseBrowser != (mode == 2) {
			t.Fatalf("unexpected rest state for mode %.0f: %+v", mode, progress)
		}
		ready, completed = progress.advance(config, "lottery", at.Add(6*time.Second))
		if !ready || completed || progress.ResumeAt != nil || progress.RestCloseBrowser {
			t.Fatalf("rest state was retained at resumption for mode %.0f: %+v", mode, progress)
		}
	}
}

func TestTemporaryRoundResetSignalsOneRedispatchWithoutChangingTheDeadline(t *testing.T) {
	at := time.Date(2026, 11, 25, 10, 0, 0, 0, time.UTC)
	until := at.Add(time.Minute)
	progress := liveLotteryProgress{ResumeAt: &until}
	progress.beginFill("redBag", "temporary", at)
	template := &localBagRestTemplate{Name: "temporary", Config: []byte(`{
		"taskType":{"value":"redBag"},"redBagRange":{"value":"diamond"},
		"participationCount":{"enabled":true,"value":1},
		"singleAccountDuration":{"enabled":true,"value":0.01},
		"winStop":{"enabled":true,"value":1},
		"cycleParticipationCount":{"enabled":true,"free":1}
	}`)}
	progress.Fill.Joined, progress.Fill.RoundJoined = 1, 1
	progress.Fill.Wins, progress.Fill.RoundWins = 1, 1
	if !progress.advanceFill(template, at.Add(time.Second)) {
		t.Fatal("a new temporary round should be possible")
	}
	if progress.Fill.RoundRevision != 1 || progress.Fill.RoundJoined != 0 || progress.Fill.RoundWins != 0 || progress.Fill.Joined != 1 || progress.Fill.Wins != 1 || !progress.ResumeAt.Equal(until) {
		t.Fatalf("round reset changed the deadline or already confirmed participation: %+v", progress.Fill)
	}
	if !progress.advanceFill(template, at.Add(2*time.Second)) || progress.Fill.RoundRevision != 1 {
		t.Fatal("polling the same round requested another redispatch")
	}
	if progress.advanceFill(template, until) || progress.Fill.RoundRevision != 1 {
		t.Fatal("an expired temporary template was redispatched")
	}
}

func TestTemporaryRedBagSpendLimitKeepsTheCurrentRound(t *testing.T) {
	at := time.Date(2026, 11, 25, 10, 0, 0, 0, time.UTC)
	until := at.Add(time.Minute)
	for _, key := range []string{"redBagSpendDiamondLimit", "cycleRedBagSpendDiamondLimit"} {
		t.Run(key, func(t *testing.T) {
			progress := liveLotteryProgress{ResumeAt: &until, RedBagDiamondBudgetUsed: 1}
			progress.beginFill("redBag", "temporary", at)
			progress.Fill.RoundRedBagDiamondBudgetUsed = 1
			template := &localBagRestTemplate{Name: "temporary", Config: []byte(`{
				"taskType":{"value":"redBag"},
				"redBagSubTypes":{"value":["heart_diamond"]},
				"` + key + `":{"enabled":true,"value":1}
			}`)}
			if !progress.advanceFill(template, at.Add(time.Second)) || progress.Fill.RoundRevision != 0 ||
				progress.Fill.RoundRedBagDiamondBudgetUsed != 1 || progress.Fill.BlockedAt != nil {
				t.Fatalf("spending must remain charged to the active temporary round: %+v", progress.Fill)
			}
		})
	}
}

func TestTemporaryFansClubRoundSpendLimitKeepsMemberMatchingAvailable(t *testing.T) {
	at := time.Date(2026, 11, 25, 10, 0, 0, 0, time.UTC)
	until := at.Add(time.Minute)
	progress := liveLotteryProgress{ResumeAt: &until, DiamondBudgetUsed: 1}
	progress.beginFill("lottery", "temporary", at)
	progress.Fill.RoundDiamondBudgetUsed = 1
	template := &localBagRestTemplate{Name: "temporary", Config: []byte(`{
		"taskType":{"value":"lottery"},"lotteryBagScope":{"value":"fansClubOnly"},
		"spendDiamondLimit":{"enabled":true,"value":2},
		"cycleLargeSpendDiamondLimit":{"enabled":true,"value":1}
	}`)}
	if !progress.advanceFill(template, at.Add(time.Second)) || progress.Fill.RoundRevision != 0 ||
		progress.Fill.RoundDiamondBudgetUsed != 1 || progress.Fill.BlockedAt != nil {
		t.Fatalf("the round spend limit prevented matching or reset the round: %+v", progress.Fill)
	}
	progress.DiamondBudgetUsed = 2
	if progress.advanceFill(template, at.Add(2*time.Second)) || progress.Fill.BlockedAt == nil {
		t.Fatalf("the total spend limit failed to stop club-only matching: %+v", progress.Fill)
	}
}
