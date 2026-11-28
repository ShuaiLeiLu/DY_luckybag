package main

import (
	"math"
	"reflect"
	"testing"
)

func TestRedBagRoundBudget(t *testing.T) {
	if got := redBagRoundBudget(map[string]any{"enabled": true, "free": float64(5)}); got != 5 {
		t.Fatalf("enabled budget = %v, want 5", got)
	}
	if got := redBagRoundBudget(map[string]any{"enabled": false}); !math.IsInf(got, 1) {
		t.Fatalf("disabled budget = %v, want +Inf", got)
	}
	if got := redBagRoundBudget(map[string]any{"enabled": true}); got != 0 {
		t.Fatalf("missing free budget = %v, want 0", got)
	}
}

func TestRedBagRoundLimit(t *testing.T) {
	participation := map[string]any{
		"cycleParticipationCount":    map[string]any{"enabled": true, "free": float64(2)},
		"cycleSingleAccountDuration": map[string]any{"enabled": true, "free": float64(99)},
	}
	if got := redBagRoundLimit(participation, 0, 2); got != "participation" {
		t.Fatalf("participation limit = %q", got)
	}
	duration := map[string]any{
		"cycleParticipationCount":    map[string]any{"enabled": true, "free": float64(99)},
		"cycleSingleAccountDuration": map[string]any{"enabled": true, "free": float64(1)},
	}
	if got := redBagRoundLimit(duration, 60_000, 0); got != "duration" {
		t.Fatalf("duration limit = %q", got)
	}
	if got := redBagRoundLimit(duration, 59_999, 0); got != "" {
		t.Fatalf("unreached limit = %q, want empty", got)
	}
}

func TestBagAccountStopReason(t *testing.T) {
	if got := bagAccountStopReason(map[string]any{
		"participationCount": map[string]any{"enabled": true, "value": float64(2)},
	}, 2, 0, 0); got != "accountParticipation" {
		t.Fatalf("participation = %q", got)
	}
	if got := bagAccountStopReason(map[string]any{
		"singleAccountDuration": map[string]any{"enabled": true, "value": float64(1)},
	}, 0, 60_000, 0); got != "accountDuration" {
		t.Fatalf("duration = %q", got)
	}
	if got := bagAccountStopReason(map[string]any{
		"winStop": map[string]any{"enabled": true, "value": float64(1)},
	}, 0, 0, 1); got != "accountWins" {
		t.Fatalf("wins = %q", got)
	}
	if got := bagAccountStopReason(map[string]any{}, 99, 99_999, 99); got != "" {
		t.Fatalf("disabled limits = %q, want empty", got)
	}
}

func TestBagOutcomeStopReason(t *testing.T) {
	if got := bagOutcomeStopReason(map[string]any{
		"cycleWinStop": map[string]any{"enabled": true, "value": float64(1)},
	}, 1, 0); got != "winCount" {
		t.Fatalf("cycle wins = %q", got)
	}
	if got := bagOutcomeStopReason(map[string]any{
		"cycleNoWinCount": map[string]any{"enabled": true, "value": float64(2)},
	}, 0, 2); got != "noWinCount" {
		t.Fatalf("cycle no-win = %q", got)
	}
	if got := bagOutcomeStopReason(map[string]any{}, 10, 10); got != "" {
		t.Fatalf("disabled cycle limits = %q, want empty", got)
	}
}

func TestTestLotterySkipReason(t *testing.T) {
	if got := testLotterySkipReason(map[string]any{}, nil); got != "" {
		t.Fatalf("nil metrics = %q, want empty", got)
	}
	if got := testLotterySkipReason(map[string]any{}, &localLotteryMetrics{RemainingSeconds: 30}); got != "remainingTimeRange" {
		t.Fatalf("remaining time = %q", got)
	}
	if got := testLotterySkipReason(map[string]any{
		"smallLimitOnlineTotal": map[string]any{"enabled": true, "value": float64(100)},
	}, &localLotteryMetrics{RemainingSeconds: 90, OnlineTotal: 200}); got != "onlineTotal" {
		t.Fatalf("online total = %q", got)
	}
	if got := testLotterySkipReason(map[string]any{
		"smallMiniMumPackageSize": map[string]any{"enabled": true, "value": float64(2)},
	}, &localLotteryMetrics{RemainingSeconds: 90, LuckyCount: 1}); got != "luckyCount" {
		t.Fatalf("lucky count = %q", got)
	}
	if got := testLotterySkipReason(map[string]any{
		"hitRate": map[string]any{"enabled": true, "value": float64(0.1)},
	}, &localLotteryMetrics{RemainingSeconds: 90, HitRate: 0.05}); got != "hitRate" {
		t.Fatalf("hit rate = %q", got)
	}
}

func TestRedBagTemplateRemaining(t *testing.T) {
	if minimum, maximum := redBagTemplateRemaining(map[string]any{}); minimum != 40 || maximum != 300 {
		t.Fatalf("default range = %v-%v", minimum, maximum)
	}
	config := map[string]any{
		"redBagRemainTimeSeconds":    map[string]any{"enabled": true},
		"redBagRemainMinTimeSeconds": map[string]any{"value": float64(50)},
		"redBagRemainMaxTimeSeconds": map[string]any{"value": float64(100)},
	}
	if minimum, maximum := redBagTemplateRemaining(config); minimum != 50 || maximum != 100 {
		t.Fatalf("configured range = %v-%v", minimum, maximum)
	}
}

func TestRedBagTemplateSubtypes(t *testing.T) {
	explicit := redBagTemplateSubtypes(map[string]any{
		"redBagSubTypes": map[string]any{"value": []any{"common_diamond", "heart_diamond"}},
	})
	if !reflect.DeepEqual(explicit, []string{"common_diamond", "heart_diamond"}) {
		t.Fatalf("explicit subtypes = %v", explicit)
	}
	gift := redBagTemplateSubtypes(map[string]any{
		"redBagRange": map[string]any{"value": "gift"},
	})
	if !reflect.DeepEqual(gift, redBagSubtypesByRange["gift"]) {
		t.Fatalf("gift subtypes = %v", gift)
	}
	if got := redBagTemplateSubtypes(map[string]any{}); !reflect.DeepEqual(got, redBagSubtypesByRange["diamond"]) {
		t.Fatalf("default subtypes = %v", got)
	}
}

func TestTestRedBagSkipReason(t *testing.T) {
	average := 100.0
	if got := testRedBagSkipReason(&localBagActivity{AverageDiamond: &average}, map[string]any{
		"redBagSingleAverageFilter": map[string]any{"enabled": true, "value": float64(50), "max": float64(80)},
	}); got != "averageDiamondRange" {
		t.Fatalf("average = %q", got)
	}
	activity := &localBagActivity{RedBagMetrics: &localRedBagMetrics{Copies: 5, TotalDiamonds: 100, RemainingSeconds: 90}}
	if got := testRedBagSkipReason(activity, map[string]any{
		"redBagCopiesCount": map[string]any{"enabled": true, "value": float64(10)},
	}); got != "copiesCount" {
		t.Fatalf("copies = %q", got)
	}
	if got := testRedBagSkipReason(activity, map[string]any{
		"redBagTotalDiamonds": map[string]any{"enabled": true, "value": float64(40), "max": float64(60)},
	}); got != "totalDiamondsRange" {
		t.Fatalf("total = %q", got)
	}
	if got := testRedBagSkipReason(&localBagActivity{RedBagMetrics: &localRedBagMetrics{RemainingSeconds: 30}}, map[string]any{
		"redBagRemainTimeSeconds":    map[string]any{"enabled": true},
		"redBagRemainMinTimeSeconds": map[string]any{"value": float64(40)},
		"redBagRemainMaxTimeSeconds": map[string]any{"value": float64(300)},
	}); got != "remainingTimeRange" {
		t.Fatalf("remaining = %q", got)
	}
	if got := testRedBagSkipReason(&localBagActivity{}, map[string]any{}); got != "" {
		t.Fatalf("empty activity = %q, want empty", got)
	}
}
