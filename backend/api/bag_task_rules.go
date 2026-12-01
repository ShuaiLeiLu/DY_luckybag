package main

import (
	"math"
	"slices"
)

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
		return 40, 300
	}
	minimum, _ := config["redBagRemainMinTimeSeconds"].(map[string]any)
	maximum, _ := config["redBagRemainMaxTimeSeconds"].(map[string]any)
	return lotteryMatchNumber(minimum), lotteryMatchNumber(maximum)
}
