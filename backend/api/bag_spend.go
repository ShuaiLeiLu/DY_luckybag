package main

import (
	"encoding/json"
	"math"
)

func bagJSONTruthy(value any) bool {
	switch value := value.(type) {
	case nil:
		return false
	case bool:
		return value
	case string:
		return value != ""
	case json.Number:
		amount, _ := value.Float64()
		return amount != 0
	case float64:
		return value != 0 && !math.IsNaN(value)
	case int:
		return value != 0
	case int64:
		return value != 0
	default:
		return true
	}
}

func taskTypeValue(config map[string]any) string {
	taskType, _ := config["taskType"].(map[string]any)
	kind, _ := taskType["value"].(string)
	return kind
}

func redBagSubTypes(config map[string]any) []any {
	values, _ := bagChoiceValue(config["redBagSubTypes"]).([]any)
	return values
}

func paidRedBagSubtype(subtype string) bool {
	switch subtype {
	case "heart_diamond", "like_diamond", "popular_gift", "fansclub_gift":
		return true
	default:
		return false
	}
}

func redBagGiftRequired(subtype string) bool {
	return subtype != "like_diamond" && paidRedBagSubtype(subtype)
}

func redBagCostOnly(config map[string]any) bool {
	hasCost := false
	for _, value := range redBagSubTypes(config) {
		if !bagJSONTruthy(value) {
			continue
		}
		subtype, _ := value.(string)
		if !paidRedBagSubtype(subtype) {
			return false
		}
		hasCost = true
	}
	return hasCost
}

func bagSpendLimitReached(config any, spent any) bool {
	limit, _ := config.(map[string]any)
	value, configured := limit["value"]
	if !configured || !bagJSONTruthy(limit["enabled"]) {
		return false
	}
	used := bagJSONNumber(spent)
	if math.IsNaN(used) {
		used = 0
	}
	return used >= bagJSONNumber(value)
}

func optionalBagRangeNumber(value any) (float64, bool) {
	if value == nil || value == "" {
		return 0, false
	}
	number := bagJSONNumber(value)
	return number, !math.IsNaN(number) && !math.IsInf(number, 0)
}

func isOutsideRedBagRange(amount any, config any) bool {
	limits, _ := config.(map[string]any)
	if !bagJSONTruthy(limits["enabled"]) {
		return false
	}
	value, valid := optionalBagRangeNumber(amount)
	if !valid {
		return false
	}
	min, hasMin := optionalBagRangeNumber(limits["value"])
	max, hasMax := optionalBagRangeNumber(limits["max"])
	return (hasMin && value < min) || (hasMax && value > max)
}

func outsideRedBagLimit(value float64, config any, lowerBound bool) bool {
	limit, _ := config.(map[string]any)
	if !bagJSONTruthy(limit["enabled"]) {
		return false
	}
	bound, valid := optionalBagRangeNumber(limit["value"])
	if !valid {
		return false
	}
	if lowerBound {
		return value < bound
	}
	return value > bound
}

func resolveBagSpendGuard(plan bagPlan, config, state map[string]any) *string {
	totalLimit, cycleLimit := "spendDiamondLimit", "cycleLargeSpendDiamondLimit"
	totalUsage, cycleUsage := "spendDiamond", "cycleSpendDiamond"
	if taskTypeValue(config) == "redBag" {
		if !redBagCostOnly(config) {
			return nil
		}
		totalLimit, cycleLimit = "redBagSpendDiamondLimit", "cycleRedBagSpendDiamondLimit"
		totalUsage, cycleUsage = "redBagSpendDiamond", "cycleRedBagSpendDiamond"
	} else if plan.Scope != "fansClubOnly" {
		return nil
	}
	if bagSpendLimitReached(config[totalLimit], state[totalUsage]) {
		reason := "total"
		return &reason
	}
	if bagSpendLimitReached(config[cycleLimit], state[cycleUsage]) {
		reason := "cycle"
		return &reason
	}
	return nil
}
