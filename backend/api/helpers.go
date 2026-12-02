package main

import (
	"encoding/json"
	"fmt"
	"math"
	"strconv"
	"time"
)

// beijingZone is the canonical UTC+8 timezone used across API schedules,
// daily history boundaries, and Feishu notifications.
var beijingZone = time.FixedZone("UTC+08", 8*60*60)

func reportSlot(reference time.Time, minute int) time.Time {
	local := reference.In(beijingZone)
	return time.Date(local.Year(), local.Month(), local.Day(), minute/60, minute%60, 0, 0, beijingZone)
}

func nextReportSlot(reference time.Time, minute int) time.Time {
	slot := reportSlot(reference, minute)
	if !slot.After(reference) {
		return slot.AddDate(0, 0, 1)
	}
	return slot
}

func readID(value any) (int64, bool) {
	id, err := strconv.ParseInt(fmt.Sprint(value), 10, 64)
	return id, err == nil && id > 0
}

func readNonnegativeCount(value any) (int64, bool) {
	count, err := strconv.ParseInt(fmt.Sprint(value), 10, 64)
	return count, err == nil && count >= 0
}

func readNonnegativeFloat(value any) (float64, bool) {
	var result float64
	switch typed := value.(type) {
	case json.Number:
		parsed, err := typed.Float64()
		if err != nil {
			return 0, false
		}
		result = parsed
	case float64:
		result = typed
	case int64:
		result = float64(typed)
	case int:
		result = float64(typed)
	default:
		return 0, false
	}
	return result, !math.IsNaN(result) && !math.IsInf(result, 0) && result >= 0
}

func readNonnegativeInt(value any) (int64, bool) {
	var text string
	switch typed := value.(type) {
	case json.Number:
		text = typed.String()
	case float64:
		if math.Trunc(typed) != typed || math.IsNaN(typed) || math.IsInf(typed, 0) {
			return 0, false
		}
		text = strconv.FormatFloat(typed, 'f', -1, 64)
	case int64:
		text = strconv.FormatInt(typed, 10)
	case int:
		text = strconv.Itoa(typed)
	default:
		return 0, false
	}
	count, err := strconv.ParseInt(text, 10, 64)
	if err != nil || count < 0 {
		return 0, false
	}
	return count, true
}
