package main

import (
	"math"
	"slices"
	"time"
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

func localBagRestDuration(config map[string]any, reason string) time.Duration {
	value, _ := localBagRestSetting(config, reason)
	return value
}

func localBagRestSetting(config map[string]any, reason string) (time.Duration, bool) {
	field := map[string]string{
		"duration": "cycleSingleAccountDurationRest", "participation": "cycleParticipationCountRest",
		"winCount": "cycleWinStopRest", "noWinCount": "cycleNoWinCountRest",
	}[reason]
	rest, configured := config[field].(map[string]any)
	minutes, valid := optionalBagRangeNumber(rest["value"])
	if !bagJSONTruthy(rest["enabled"]) || !valid || minutes <= 0 {
		return 0, configured
	}
	// Use whole milliseconds, the unit used by the original deadline.
	const maxMillis = (1<<63 - 1) / int64(time.Millisecond)
	millis := min(float64(maxMillis), minutes*float64(time.Minute/time.Millisecond))
	return time.Duration(millis) * time.Millisecond, true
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
		return defaultRedBagMinRemainSeconds, defaultRedBagMaxRemainSeconds
	}
	minimum, _ := config["redBagRemainMinTimeSeconds"].(map[string]any)
	maximum, _ := config["redBagRemainMaxTimeSeconds"].(map[string]any)
	return lotteryMatchNumber(minimum), lotteryMatchNumber(maximum)
}
