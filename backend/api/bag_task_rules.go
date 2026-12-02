package main

import (
	"math"
	"slices"
)

const (
	defaultLotteryMinRemainSeconds = 40.0
	defaultLotteryMaxRemainSeconds = 600.0
	defaultRedBagMinRemainSeconds  = 40.0
	defaultRedBagMaxRemainSeconds  = 300.0
)

func lotteryTemplateRemaining(config map[string]any) (float64, float64) {
	master, _ := config["smallRemainTimeSeconds"].(map[string]any)
	if !bagJSONTruthy(master["enabled"]) {
		return defaultLotteryMinRemainSeconds, defaultLotteryMaxRemainSeconds
	}
	minimum, _ := config["smallRemainMinTimeSeconds"].(map[string]any)
	maximum, _ := config["smallRemainMaxTimeSeconds"].(map[string]any)
	return lotteryMatchNumber(minimum), lotteryMatchNumber(maximum)
}

func testLotterySkipReason(config map[string]any, metrics *localLotteryMetrics) string {
	if metrics == nil {
		return ""
	}
	minTime, maxTime := lotteryTemplateRemaining(config)
	seconds := float64(metrics.RemainingSeconds)
	if seconds < minTime || seconds > maxTime {
		return "remainingTimeRange"
	}
	for _, limit := range []struct {
		field  string
		metric float64
		lower  bool
		reason string
	}{
		{"smallLimitOnlineTotal", float64(metrics.OnlineTotal), false, "onlineTotal"},
		{"smallMiniMumPackageSize", float64(metrics.LuckyCount), true, "luckyCount"},
		{"hitRate", metrics.HitRate, true, "hitRate"},
	} {
		field, _ := config[limit.field].(map[string]any)
		if !bagJSONTruthy(field["enabled"]) {
			continue
		}
		bound := lotteryMatchNumber(field)
		if limit.field == "smallMiniMumPackageSize" {
			bound = minimumPackageSizeNumber(field, false)
		}
		if (limit.lower && limit.metric < bound) || (!limit.lower && limit.metric > bound) {
			return limit.reason
		}
	}
	return ""
}

func minimumPackageSizeNumber(field map[string]any, paid bool) float64 {
	key := "free"
	if paid {
		key = "paid"
	}
	if value, exists := field[key]; exists && value != nil && value != "" {
		if number := bagJSONNumber(value); !math.IsNaN(number) && !math.IsInf(number, 0) {
			return max(0, math.Floor(number))
		}
	}
	if number := lotteryMatchNumber(field); !math.IsNaN(number) {
		return max(0, math.Floor(number))
	}
	return 2
}

func lotteryMatchNumber(field map[string]any) float64 {
	value, exists := field["value"]
	if !exists {
		return math.NaN()
	}
	number := bagJSONNumber(value)
	if math.IsInf(number, 0) {
		return math.NaN()
	}
	return number
}

func (run *localBagRunProgress) accountStopReason(config map[string]any, elapsed int64, related localBagAccountUsage) string {
	var peerStart localBagPeerStart
	if run.PeerStart != nil {
		peerStart = *run.PeerStart
	}
	joined := run.Joined - run.AccountJoinedStart + related.joined - peerStart.Joined
	runTime := run.AccountRunTime - run.AccountRunTimeStart + elapsed + related.runTime - peerStart.RunTime
	var wins int
	if limit, _ := config["winStop"].(map[string]any); bagJSONTruthy(limit["enabled"]) {
		wins = localBagWinCount(run.Activities[run.AccountActivityStart:]) + localBagWinCount(related.activities) - peerStart.Wins
	}
	return bagAccountStopReason(config, joined, runTime, int64(wins))
}

func bagAccountStopReason(config map[string]any, joined, runTime, wins int64) string {
	if bagSpendLimitReached(config["participationCount"], float64(joined)) {
		return "accountParticipation"
	}
	duration, _ := config["singleAccountDuration"].(map[string]any)
	if value, configured := duration["value"]; configured && bagJSONTruthy(duration["enabled"]) {
		seconds := bagJSONNumber(value) * 60
		if float64(runTime) >= seconds*1000 {
			return "accountDuration"
		}
	}
	limit, _ := config["winStop"].(map[string]any)
	if !bagJSONTruthy(limit["enabled"]) {
		return ""
	}
	if bagSpendLimitReached(limit, float64(wins)) {
		return "accountWins"
	}
	return ""
}

func localBagWinCount(activities []localBagActivity) int {
	wins := 0
	for _, activity := range activities {
		if activity.Stage == "won" {
			wins++
		}
	}
	return wins
}

func testBagOutcomeStopReason(config map[string]any, activities []localBagActivity) string {
	var wins, withoutWin int64
	for _, activity := range activities {
		switch activity.Stage {
		case "won":
			wins++
			withoutWin = 0
		case "lost":
			withoutWin++
		}
	}
	return bagOutcomeStopReason(config, wins, withoutWin)
}

func bagOutcomeStopReason(config map[string]any, wins, withoutWin int64) string {
	if bagSpendLimitReached(config["cycleWinStop"], float64(wins)) {
		return "winCount"
	}
	if bagSpendLimitReached(config["cycleNoWinCount"], float64(withoutWin)) {
		return "noWinCount"
	}
	return ""
}

func redBagRoundLimit(config map[string]any, elapsed, joined int64) string {
	if float64(joined) >= redBagRoundBudget(config["cycleParticipationCount"]) {
		return "participation"
	}
	seconds := redBagRoundBudget(config["cycleSingleAccountDuration"]) * 60
	if float64(elapsed) >= seconds*1000 {
		return "duration"
	}
	return ""
}

func redBagRoundBudget(setting any) float64 {
	field, _ := setting.(map[string]any)
	if !bagJSONTruthy(field["enabled"]) {
		return math.Inf(1)
	}
	// The original uses the free budget even for fully paid selections.
	limit := bagJSONNumber(field["free"])
	if math.IsNaN(limit) {
		return 0
	}
	return limit
}

var redBagSubtypesByRange = map[string][]string{
	"diamond": {"common_diamond", "heart_diamond", "like_diamond"},
	"gift":    {"common_gift", "popular_gift", "fansclub_gift"},
	"all":     {"common_diamond", "heart_diamond", "like_diamond", "common_gift", "popular_gift", "fansclub_gift"},
}

func redBagTemplateSubtypes(config map[string]any) []string {
	var candidates []string
	for _, value := range redBagSubTypes(config) {
		subtype, _ := value.(string)
		if collectedRedBagSubtypeType(subtype) != 0 && !slices.Contains(candidates, subtype) {
			candidates = append(candidates, subtype)
		}
	}
	if len(candidates) != 0 {
		return candidates
	}
	rangeName, _ := bagChoiceValue(config["redBagRange"]).(string)
	if available := redBagSubtypesByRange[rangeName]; available != nil {
		return available
	}
	return redBagSubtypesByRange["diamond"]
}

func redBagTemplateRemaining(config map[string]any) (float64, float64) {
	master, _ := config["redBagRemainTimeSeconds"].(map[string]any)
	if !bagJSONTruthy(master["enabled"]) {
		return defaultRedBagMinRemainSeconds, defaultRedBagMaxRemainSeconds
	}
	minimum, _ := config["redBagRemainMinTimeSeconds"].(map[string]any)
	maximum, _ := config["redBagRemainMaxTimeSeconds"].(map[string]any)
	return lotteryMatchNumber(minimum), lotteryMatchNumber(maximum)
}

var localRedBagFixtures = [...]struct {
	average          float64
	copies           int
	remainingSeconds int
}{
	{2, 10, 30}, {5, 16, 40}, {10, 12, 180}, {20, 20, 200}, {50, 10, 90}, {100, 20, 120},
}

func testRedBagSkipReason(activity *localBagActivity, config map[string]any) string {
	if activity.AverageDiamond != nil && isOutsideRedBagRange(*activity.AverageDiamond, config["redBagSingleAverageFilter"]) {
		return "averageDiamondRange"
	}
	metrics := activity.RedBagMetrics
	if metrics == nil {
		return ""
	}
	if outsideRedBagLimit(float64(metrics.Copies), config["redBagCopiesCount"], true) {
		return "copiesCount"
	}
	if isOutsideRedBagRange(metrics.TotalDiamonds, config["redBagTotalDiamonds"]) {
		return "totalDiamondsRange"
	}
	seconds := float64(metrics.RemainingSeconds)
	minimum, maximum := redBagTemplateRemaining(config)
	if seconds < minimum || seconds > maximum {
		return "remainingTimeRange"
	}
	return ""
}
