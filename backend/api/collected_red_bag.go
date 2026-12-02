package main

import (
	"errors"
	"slices"
)

func redBagPanelMatchesTemplate(config map[string]any, subtype string, rawPanel any) bool {
	panel, hasPanel := rawPanel.(map[string]any)
	if !hasPanel {
		return false
	}
	count := func(key string) (float64, bool) {
		if panel[key] == nil {
			return 0, true
		}
		value, exact := readNonnegativeCount(panel[key])
		return float64(value), exact
	}
	total, known := count("prizeCount")
	if !known || isOutsideRedBagRange(total, config["redBagTotalDiamonds"]) {
		return false
	}
	if subtype == "popular_gift" || subtype == "fansclub_gift" {
		return true
	}
	copies, known := count("copiesCount")
	if !known || outsideRedBagLimit(copies, config["redBagCopiesCount"], true) {
		return false
	}
	return total == 0 || copies == 0 || !isOutsideRedBagRange(total/copies, config["redBagSingleAverageFilter"])
}

const diamondRedBagType = 1
const giftRedBagType = 2

type collectedRedBagDetails struct {
	Type *int `json:"type,omitempty"`
	collectedRedBagMetrics
}

type collectedRedBagMetrics struct {
	SubType        string   `json:"redBagSubType,omitempty"`
	CopiesCount    *int64   `json:"copiesCount,omitempty"`
	PrizeCount     *int64   `json:"prizeCount,omitempty"`
	AverageDiamond *float64 `json:"averageDiamond,omitempty"`
}

type collectedRedBagCriteria struct {
	kind                   int
	subtypes               []string
	minPrize, maxPrize     *float64
	minCopies              *float64
	minAverage, maxAverage *float64
}

func collectedRedBagSubtypeType(subtype string) int {
	if slices.Contains(redBagSubtypesByRange["diamond"], subtype) {
		return diamondRedBagType
	}
	if slices.Contains(redBagSubtypesByRange["gift"], subtype) {
		return giftRedBagType
	}
	return 0
}

func readCollectedRedBagDetails(fields map[string]any) (*collectedRedBagDetails, error) {
	var details collectedRedBagDetails
	if value := fields["type"]; value != nil {
		kind := bagJSONNumber(value)
		if kind != diamondRedBagType && kind != giftRedBagType {
			return nil, errors.New("type 必须是钻石或礼物红包类型")
		}
		typed := int(kind)
		details.Type = &typed
	}
	if value := fields["redBagSubType"]; value != nil {
		subtype, _ := value.(string)
		if details.Type == nil || collectedRedBagSubtypeType(subtype) != *details.Type {
			return nil, errors.New("redBagSubType 需要对应的红包类型")
		}
		details.SubType = subtype
	}
	// The original collector uploads luckyCount and average for red packets.
	for _, item := range []struct {
		name        string
		value       any
		destination **int64
	}{
		{"copiesCount", redBagMetricValue(fields, "copiesCount", "luckyCount"), &details.CopiesCount},
		{"prizeCount", fields["prizeCount"], &details.PrizeCount},
	} {
		if item.value != nil {
			count, ok := readNonnegativeCount(item.value)
			if !ok {
				return nil, errors.New(item.name + " 必须是非负整数")
			}
			*item.destination = &count
		}
	}
	if value := redBagMetricValue(fields, "averageDiamond", "average"); value != nil {
		average, ok := readNonnegativeFloat(value)
		if !ok {
			return nil, errors.New("averageDiamond 必须是非负数")
		}
		details.AverageDiamond = &average
	}
	if details == (collectedRedBagDetails{}) {
		return nil, nil
	}
	return &details, nil
}

func redBagMetricValue(fields map[string]any, name, originalName string) any {
	if value := fields[name]; value != nil {
		return value
	}
	return fields[originalName]
}

func (criteria *collectedRedBagCriteria) readFilter(name string, value any) bool {
	switch name {
	case "redBagType":
		kind, ok := readID(value)
		if !ok || (kind != diamondRedBagType && kind != giftRedBagType) {
			return false
		}
		criteria.kind = int(kind)
	case "redBagSubTypes":
		items, ok := value.([]any)
		if !ok || len(items) == 0 {
			return false
		}
		for _, item := range items {
			subtype, _ := item.(string)
			if collectedRedBagSubtypeType(subtype) == 0 {
				return false
			}
			criteria.subtypes = append(criteria.subtypes, subtype)
		}
	case "minPrizeCount", "maxPrizeCount", "minCopiesCount", "minAverageDiamond", "maxAverageDiamond":
		number, ok := readNonnegativeFloat(value)
		if !ok {
			return false
		}
		switch name {
		case "minPrizeCount":
			criteria.minPrize = &number
		case "maxPrizeCount":
			criteria.maxPrize = &number
		case "minCopiesCount":
			criteria.minCopies = &number
		case "minAverageDiamond":
			criteria.minAverage = &number
		case "maxAverageDiamond":
			criteria.maxAverage = &number
		}
	default:
		return false
	}
	return true
}

func (criteria collectedRedBagCriteria) valid() bool {
	if len(criteria.subtypes) == 0 ||
		!validOptionalNonnegative(criteria.minPrize) ||
		!validOptionalNonnegative(criteria.maxPrize) ||
		!validOptionalNonnegative(criteria.minCopies) ||
		!validOptionalNonnegative(criteria.minAverage) ||
		!validOptionalNonnegative(criteria.maxAverage) ||
		(criteria.minPrize != nil && criteria.maxPrize != nil && *criteria.minPrize > *criteria.maxPrize) ||
		(criteria.minAverage != nil && criteria.maxAverage != nil && *criteria.minAverage > *criteria.maxAverage) {
		return false
	}
	for _, subtype := range criteria.subtypes {
		if criteria.kind != 0 && collectedRedBagSubtypeType(subtype) != criteria.kind {
			return false
		}
	}
	return true
}

func (criteria collectedRedBagCriteria) includes(room *collectedMatchRoom) (eligible, known bool) {
	if (criteria.kind != 0 && room.Type != nil && float64(criteria.kind) != *room.Type) ||
		(room.SubType != "" && !slices.Contains(criteria.subtypes, room.SubType)) {
		return false, true
	}
	known = room.Type != nil && room.SubType != ""
	for _, limit := range []struct {
		value            *int64
		minimum, maximum *float64
	}{{room.PrizeCount, criteria.minPrize, criteria.maxPrize}, {room.CopiesCount, criteria.minCopies, nil}} {
		if limit.minimum == nil && limit.maximum == nil {
			continue
		}
		if limit.value == nil {
			known = false
			continue
		}
		count := float64(*limit.value)
		if (limit.minimum != nil && count < *limit.minimum) || (limit.maximum != nil && count > *limit.maximum) {
			return false, true
		}
	}
	if criteria.minAverage != nil || criteria.maxAverage != nil {
		if room.AverageDiamond == nil {
			known = false
		} else if (criteria.minAverage != nil && *room.AverageDiamond < *criteria.minAverage) ||
			(criteria.maxAverage != nil && *room.AverageDiamond > *criteria.maxAverage) {
			return false, true
		}
	}
	return true, known
}
