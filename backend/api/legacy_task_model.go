package main

import (
	_ "embed"
	"encoding/json"
	"math"
	"slices"
	"strconv"
	"strings"
)

//go:embed legacy_task_template_defaults.json
var legacyTaskTemplateDefaults []byte

var legacyTaskFieldAliases = map[string]map[string]string{
	"1": {
		"spendDiamondLimit": "smallSpendDiamondLimit", "cycleLargeSpendDiamondLimit": "cycleSmallSpendDiamondLimit",
	},
	"2": {
		"hitRate": "largeHitRate", "secondInspect": "largeSecondInspect", "smallMiniMumPackageSize": "largeMiniMumPackageSize",
		"smallLimitOnlineTotal": "largeLimitOnlineTotal", "smallRemainTimeSeconds": "largeRemainTimeSeconds",
		"smallRemainMinTimeSeconds": "largeRemainMinTimeSeconds", "smallRemainMaxTimeSeconds": "largeRemainMaxTimeSeconds",
	},
	"7": {
		"hitRate": "lasLargeHitRate", "secondInspect": "lasLargeSecondInspect", "spendDiamondLimit": "lasLargeSpendDiamondLimit",
		"smallLimitOnlineTotal": "lasLimitOnlineTotal", "smallRemainTimeSeconds": "lasRemainTimeSeconds",
		"smallRemainMinTimeSeconds": "lasRemainMinTimeSeconds", "smallRemainMaxTimeSeconds": "lasRemainMaxTimeSeconds",
	},
	"8": {
		"hitRate": "lapHitRate", "secondInspect": "lapSecondInspect", "spendDiamondLimit": "lapSpendDiamondLimit",
		"cycleWinStop": "lapWinStop", "smallLimitOnlineTotal": "lapLimitOnlineTotal", "smallRemainTimeSeconds": "lapRemainTimeSeconds",
		"smallRemainMinTimeSeconds": "lapRemainMinTimeSeconds", "smallRemainMaxTimeSeconds": "lapRemainMaxTimeSeconds",
	},
}

func legacySetting(config map[string]any, key string) map[string]any {
	field, _ := config[key].(map[string]any)
	return field
}

func legacyMemberNumber(field map[string]any, key string) float64 {
	value, present := field[key]
	if !present {
		return math.NaN()
	}
	return bagJSONNumber(value)
}

func legacyNonnegative(number float64) float64 {
	if math.IsNaN(number) || math.IsInf(number, 0) || number <= 0 {
		return 0
	}
	return number
}

func legacyChoice(raw any) string {
	value, _ := bagChoiceValue(raw).(string)
	return value
}

func legacyChoiceOr(raw any, fallback string, choices ...string) string {
	value := legacyChoice(raw)
	if slices.Contains(choices, value) {
		return value
	}
	return fallback
}

func normalizeLegacyTaskTemplate(raw json.RawMessage, standalone bool) (json.RawMessage, error) {
	config, err := decodeLocalBagConfig(raw)
	if err != nil {
		return raw, nil
	}
	mode, hasMode := legacySetting(config, "mode")["value"]
	version := legacyMemberNumber(config, "taskModelVersion")
	if !hasMode && !slices.Contains([]float64{1, 2, 3, 4}, version) {
		return raw, nil
	}
	defaults, err := decodeLocalBagConfig(legacyTaskTemplateDefaults)
	if err != nil {
		return nil, err
	}
	if standalone {
		base, err := decodeLocalBagConfig(legacyTaskTemplateDefaults)
		if err != nil {
			return nil, err
		}
		for key, value := range config {
			base[key] = value
		}
		config = base
	}
	numericMode, isNumber := mode.(json.Number)
	modeNumber, _ := numericMode.Float64()
	aliasMode, isText := mode.(string)
	if !isText && isNumber {
		aliasMode = strconv.FormatFloat(modeNumber, 'g', -1, 64)
	}
	if !slices.Contains([]float64{2, 3, 4, 5}, version) {
		for target, source := range legacyTaskFieldAliases[aliasMode] {
			destination, legacy := legacySetting(config, target), legacySetting(config, source)
			if destination == nil {
				continue
			}
			for _, member := range []string{"enabled", "value"} {
				if value, present := legacy[member]; present {
					destination[member] = value
				}
			}
		}
		if average := legacySetting(config, "averageDiamondSize"); average != nil && slices.Contains([]float64{1, 3, 5, 6, 7}, modeNumber) {
			average["enabled"] = false
		}
	}
	kind := "lottery"
	if legacySetting(config, "taskType")["value"] == "redBag" || modeNumber == 4 {
		kind = "redBag"
	}
	config["taskType"] = map[string]any{"value": kind}
	normalizeLegacyRest(config, defaults, version)
	normalizeLegacyLotterySettings(config, defaults, kind)
	normalizeLegacyPacketSettings(config)
	normalizeLegacyWait(config, defaults)
	config["taskModelVersion"] = json.Number("5")
	// The original model emits the fields it recognizes, with the current labels.
	for key, fallback := range defaults {
		defaultField, boxed := fallback.(map[string]any)
		value, present := config[key]
		field, isObject := value.(map[string]any)
		if !present || (boxed && !isObject) {
			continue
		}
		if label, labeled := defaultField["label"]; isObject && labeled {
			field["label"] = label
		}
		defaults[key] = value
	}
	return json.Marshal(defaults)
}

func normalizeLegacyRest(config, defaults map[string]any, version float64) {
	stop := legacySetting(config, "stopRest")
	for _, key := range []string{"cycleSingleAccountDurationRest", "cycleParticipationCountRest", "cycleWinStopRest", "cycleNoWinCountRest"} {
		fallback := legacyMemberNumber(legacySetting(defaults, key), "value")
		if stop != nil {
			fallback = legacyNonnegative(legacyMemberNumber(stop, "value"))
			if stop["enabled"] == false {
				fallback = 0
			}
		}
		field := legacySetting(config, key)
		if version < 4 || field == nil {
			config[key] = map[string]any{"enabled": true, "value": fallback}
			continue
		}
		value := legacyMemberNumber(field, "value")
		if field["value"] == nil || math.IsNaN(value) {
			value = fallback
		}
		field["value"] = legacyNonnegative(value)
	}
	restType := legacySetting(config, "cycleRestType")
	if version < 4 || restType == nil {
		restType = map[string]any{"enabled": true, "value": legacySetting(config, "stopRestType")["value"]}
	}
	kind := legacyMemberNumber(restType, "value")
	if kind != 1 && kind != 2 && kind != 3 {
		kind = 2
	}
	restType["value"] = kind
	config["cycleRestType"] = restType
	field := legacySetting(config, "cycleRestTaskTemplateId")
	if field == nil {
		field = map[string]any{"enabled": true}
	}
	if !bagJSONTruthy(field["value"]) {
		field["value"] = ""
	}
	config["cycleRestTaskTemplateId"] = field
}

func normalizeLegacyLotterySettings(config, defaults map[string]any, kind string) {
	if !bagJSONTruthy(config["allowAdjustment"]) {
		config["allowAdjustment"] = map[string]any{"enabled": false}
	}
	order := bagJSONNumber(bagChoiceValue(config["selectLiveRoom"]))
	if order != 1 && order != 2 {
		order = 1
	}
	config["selectLiveRoom"] = map[string]any{"enabled": legacySetting(config, "selectLiveRoom")["enabled"] != false, "value": order}
	joinMode := "fixed"
	if legacySetting(config, "smartSelectJoinCount")["enabled"] == true {
		joinMode = "smart"
	}
	config["joinCountMode"] = map[string]any{"value": legacyChoiceOr(config["joinCountMode"], joinMode, "fixed", "smart")}
	roomLimit := bagJSONNumber(bagChoiceValue(config["maxAccountsPerRoom"]))
	config["maxAccountsPerRoom"] = map[string]any{"value": max(1, min(20, math.Round(legacyNonnegative(roomLimit))))}
	scope := "all"
	for _, key := range []string{"joinFansClub", "smallJoinFansClub", "physicalJoinFansClub", "commandJoinFansClub", "lasLargeJoinFansClub", "lapJoinFansClub"} {
		if config[key] != nil {
			if legacySetting(config, key)["enabled"] == false {
				scope = "freeOnly"
			}
			break
		}
	}
	config["lotteryBagScope"] = map[string]any{"value": legacyChoiceOr(config["lotteryBagScope"], scope, "all", "fansClubOnly", "freeOnly")}

	probability := legacySetting(config, "secondInspect")
	threshold := func(value, fallback float64) float64 {
		if value = legacyNonnegative(value); value == 0 {
			return fallback
		}
		return max(.01, min(.99, value))
	}
	legacy := threshold(legacyMemberNumber(probability, "value"), .05)
	config["secondInspect"] = map[string]any{
		"enabled": probability["enabled"] != false,
		"free":    threshold(legacyMemberNumber(probability, "free"), legacy),
		"paid":    threshold(legacyMemberNumber(probability, "paid"), legacy),
	}
	pkgSize := legacySetting(config, "smallMiniMumPackageSize")
	pkgFallback := max(0, math.Floor(legacyNonnegative(bagJSONNumber(legacySetting(defaults, "smallMiniMumPackageSize")["free"]))))
	if oldPkg := legacyMemberNumber(pkgSize, "value"); pkgSize["value"] != nil && pkgSize["value"] != "" && !math.IsNaN(oldPkg) && !math.IsInf(oldPkg, 0) {
		pkgFallback = max(0, math.Floor(oldPkg))
	}
	readPkg := func(key string) float64 {
		raw := pkgSize[key]
		if raw == nil || raw == "" {
			return pkgFallback
		}
		num := bagJSONNumber(raw)
		if math.IsNaN(num) || math.IsInf(num, 0) {
			return pkgFallback
		}
		return max(0, math.Floor(num))
	}
	config["smallMiniMumPackageSize"] = map[string]any{
		"enabled": pkgSize["enabled"] == true,
		"free":    readPkg("free"),
		"paid":    readPkg("paid"),
	}
	for _, key := range []string{"cycleSingleAccountDuration", "cycleParticipationCount"} {
		field := legacySetting(config, key)
		baseline := legacySetting(defaults, key)
		free, paid := bagJSONNumber(baseline["free"]), bagJSONNumber(baseline["paid"])
		_, hasFree := field["free"]
		if old := legacyNonnegative(legacyMemberNumber(field, "value")); !hasFree && old > 0 {
			free, paid = old, 0
		}
		if field["free"] != nil {
			free = bagJSONNumber(field["free"])
		}
		if field["paid"] != nil {
			paid = bagJSONNumber(field["paid"])
		}
		if kind == "redBag" {
			paid = 0
		}
		config[key] = map[string]any{"enabled": field["enabled"] != false, "free": math.Round(legacyNonnegative(free)), "paid": math.Round(legacyNonnegative(paid))}
	}
	config["bagMixStrategy"] = map[string]any{"value": legacyChoiceOr(config["bagMixStrategy"], "freeFirst", "freeFirst", "paidFirst", "ratio", "pattern")}
	pattern := strings.NewReplacer("免费", "F", "付费", "P", "免", "F", "付", "P").Replace(legacyPatternText(bagChoiceValue(config["bagMixPattern"])))
	pattern = strings.Map(func(char rune) rune {
		if char == 'F' || char == 'P' {
			return char
		}
		return -1
	}, strings.ToUpper(pattern))
	if pattern == "" {
		pattern = "FFFP"
	}
	config["bagMixPattern"] = map[string]any{"value": pattern[:min(32, len(pattern))]}
	rangeField := legacySetting(config, "lotteryRange")
	fallback := "all"
	if average := legacySetting(config, "averageDiamondSize"); rangeField == nil && bagJSONTruthy(average["enabled"]) && legacyMemberNumber(average, "value") > 10 {
		fallback = "large"
	}
	if rangeField == nil {
		rangeField = map[string]any{}
	}
	rangeField["value"] = legacyChoiceOr(config["lotteryRange"], fallback, "all", "small", "large", "custom")
	config["lotteryRange"] = rangeField
	for _, key := range []string{"minAverageDiamond", "maxAverageDiamond"} {
		field := legacySetting(config, key)
		value := config[key]
		if field != nil {
			value = field["value"]
		}
		number := bagJSONNumber(value)
		present := value != nil && value != "" && !math.IsNaN(number) && !math.IsInf(number, 0)
		if field == nil {
			field = map[string]any{"value": legacySetting(defaults, key)["value"]}
		}
		if present {
			field["value"] = math.Round(max(0, min(1000000, number)))
		} else if _, hasValue := field["value"]; !hasValue {
			field["value"] = legacySetting(defaults, key)["value"]
		}
		config[key] = field
	}
}

func legacyPatternText(value any) string {
	switch value := value.(type) {
	case string:
		return value
	case []any:
		var text strings.Builder
		for _, item := range value {
			text.WriteString(legacyPatternText(item))
		}
		return text.String()
	default:
		return ""
	}
}

func normalizeLegacyPacketSettings(config map[string]any) {
	raw := config["redBagRange"]
	field := legacySetting(config, "redBagRange")
	if field == nil {
		field = map[string]any{}
	}
	field["value"] = legacyChoiceOr(raw, "diamond", "all", "diamond", "gift")
	config["redBagRange"] = field
	options := legacySetting(config, "redBagSubTypes")
	if options == nil {
		options = map[string]any{}
	}
	options["value"] = redBagTemplateSubtypes(config)
	config["redBagSubTypes"] = options
	copies := legacySetting(config, "redBagCopiesCount")
	if copies == nil {
		copies = map[string]any{}
	}
	copies["enabled"] = copies["enabled"] == true
	copies["value"] = max(1, math.Floor(legacyNonnegative(legacyMemberNumber(copies, "value"))))
	config["redBagCopiesCount"] = copies
}

func normalizeLegacyWait(config, defaults map[string]any) {
	wait := legacySetting(config, "beforeJoinWait")
	if wait == nil {
		wait = map[string]any{}
	}
	wait["enabled"] = wait["enabled"] == true
	config["beforeJoinWait"] = wait
	fields := make([]map[string]any, 0, 2)
	for _, key := range []string{"beforeJoinWaitMinSeconds", "beforeJoinWaitMaxSeconds"} {
		field := legacySetting(config, key)
		if field == nil {
			field = map[string]any{}
		}
		value := legacyMemberNumber(field, "value")
		if math.IsNaN(value) || math.IsInf(value, 0) {
			value = legacyMemberNumber(legacySetting(defaults, key), "value")
		}
		field["value"] = max(0, min(60, math.Floor(value)))
		config[key] = field
		fields = append(fields, field)
	}
	if bagJSONNumber(fields[0]["value"]) > bagJSONNumber(fields[1]["value"]) {
		fields[0]["value"], fields[1]["value"] = fields[1]["value"], fields[0]["value"]
	}
}
