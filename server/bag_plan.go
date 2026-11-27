package main

import (
	"encoding/json"
	"math"
	"math/big"
	"net/http"
	"regexp"
	"strconv"
	"strings"
)

const bagPatternLimit = 32
const bagMixWeightLimit = 99
const jsWhitespace = "\t\n\v\f\r \u00a0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200a\u2028\u2029\u202f\u205f\u3000\ufeff"

var bagPatternToken = regexp.MustCompile(`(?i:free|paid|pay|vip|f|p)|免费|付费`)
var bagBudgetDecimal = regexp.MustCompile(`^[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$`)
var bagBudgetRadix = regexp.MustCompile(`^0(?:[xX][0-9a-fA-F]+|[oO][0-7]+|[bB][01]+)$`)

type bagMix struct {
	Strategy string   `json:"strategy"`
	Pattern  []string `json:"pattern"`
	Free     *float64 `json:"free"`
	Paid     *float64 `json:"paid"`
}

type bagPlan struct {
	Scope       string     `json:"scope"`
	FreeChecked bool       `json:"freeChecked"`
	PaidChecked bool       `json:"paidChecked"`
	Time        *bagBudget `json:"time"`
	Count       *bagBudget `json:"count"`
	Mix         bagMix     `json:"mix"`
}

type bagBudget struct {
	Free *float64 `json:"free"`
	Paid *float64 `json:"paid"`
}

func bagArrayToken(value any) string {
	for {
		switch entry := value.(type) {
		case string:
			switch strings.Trim(entry, jsWhitespace) {
			case "free", "f", "F", "免费":
				return "free"
			case "paid", "p", "P", "付费":
				return "paid"
			}
			return ""
		case []any:
			if len(entry) != 1 {
				return ""
			}
			value = entry[0]
		default:
			return ""
		}
	}
}

func bagPattern(value any) []string {
	var pattern []string
	switch input := value.(type) {
	case string:
		for _, token := range bagPatternToken.FindAllString(input, bagPatternLimit) {
			switch strings.ToLower(token) {
			case "free", "f", "免费":
				pattern = append(pattern, "free")
			default:
				pattern = append(pattern, "paid")
			}
		}
	case []any:
		for _, item := range input {
			if token := bagArrayToken(item); token != "" {
				pattern = append(pattern, token)
			}
			if len(pattern) == bagPatternLimit {
				break
			}
		}
	}
	if len(pattern) == 0 {
		return []string{"free", "free", "free", "paid"}
	}
	return pattern
}

func bagChoiceValue(input any) any {
	if field, ok := input.(map[string]any); ok {
		return field["value"]
	}
	return input
}

func resolveBagPlan(config map[string]any) bagPlan {
	scope, _ := bagChoiceValue(config["lotteryBagScope"]).(string)
	if scope != "freeOnly" && scope != "fansClubOnly" {
		scope = "all"
	}
	strategy, _ := bagChoiceValue(config["bagMixStrategy"]).(string)
	if strategy != "paidFirst" && strategy != "ratio" && strategy != "pattern" {
		strategy = "freeFirst"
	}
	timeBudget := resolveBagBudget(config["cycleSingleAccountDuration"], 60_000)
	countBudget := resolveBagBudget(config["cycleParticipationCount"], 1)
	weights := resolveBagMixWeights(countBudget, timeBudget)
	return bagPlan{
		Scope: scope, FreeChecked: scope != "fansClubOnly", PaidChecked: scope != "freeOnly",
		Time:  timeBudget,
		Count: countBudget,
		Mix:   bagMix{Strategy: strategy, Pattern: bagPattern(bagChoiceValue(config["bagMixPattern"])), Free: weights.Free, Paid: weights.Paid},
	}
}

func resolveBagMixWeights(count, duration *bagBudget) bagBudget {
	basis := count
	if basis == nil {
		basis = duration
	}
	one := 1.0
	equal := bagBudget{Free: &one, Paid: &one}
	if basis == nil || (basis.Free != nil && *basis.Free == 0) || (basis.Paid != nil && *basis.Paid == 0) {
		return equal
	}
	if basis.Free == nil || basis.Paid == nil {
		if basis.Free == nil {
			equal.Free = nil
		}
		if basis.Paid == nil {
			equal.Paid = nil
		}
		return equal
	}
	free := math.Round(*basis.Free)
	paid := math.Round(*basis.Paid)
	if free == 0 || paid == 0 {
		return equal
	}
	divisor, remainder := free, paid
	for remainder != 0 {
		divisor, remainder = remainder, math.Mod(divisor, remainder)
	}
	free /= divisor
	paid /= divisor
	if largest := max(free, paid); largest > bagMixWeightLimit {
		scale := bagMixWeightLimit / largest
		free = max(1, math.Round(free*scale))
		paid = max(1, math.Round(paid*scale))
	}
	return bagBudget{Free: &free, Paid: &paid}
}

func resolveBagBudget(value any, scale float64) *bagBudget {
	config, _ := value.(map[string]any)
	enabled, _ := config["enabled"].(bool)
	if !enabled {
		return nil
	}
	return &bagBudget{Free: bagBudgetAmount(config["free"], scale), Paid: bagBudgetAmount(config["paid"], scale)}
}

func bagBudgetAmount(value any, scale float64) *float64 {
	amount := bagJSONNumber(value)
	if math.IsNaN(amount) {
		amount = 0
	}
	amount = max(0, amount) * scale
	if math.IsInf(amount, 1) {
		return nil
	}
	return &amount
}

func bagJSONNumber(value any) float64 {
	for {
		list, isList := value.([]any)
		if !isList {
			break
		}
		if len(list) == 0 {
			return 0
		}
		if len(list) != 1 {
			return math.NaN()
		}
		value = list[0]
		if _, isBool := value.(bool); isBool {
			return math.NaN()
		}
	}
	switch entry := value.(type) {
	case nil:
		return 0
	case float64:
		return entry
	case json.Number:
		amount, _ := entry.Float64()
		return amount
	case string:
		entry = strings.Trim(entry, jsWhitespace)
		switch {
		case entry == "":
			return 0
		case entry == "Infinity" || entry == "+Infinity":
			return math.Inf(1)
		case entry == "-Infinity":
			return math.Inf(-1)
		case bagBudgetDecimal.MatchString(entry):
			amount, _ := strconv.ParseFloat(entry, 64)
			return amount
		case bagBudgetRadix.MatchString(entry):
			integer, _ := new(big.Int).SetString(entry, 0)
			amount, _ := integer.Float64()
			return amount
		}
	case bool:
		if entry {
			return 1
		}
		return 0
	}
	return math.NaN()
}

func previewBagPlan(w http.ResponseWriter, request *http.Request) {
	config, ok := body(request)["config"].(map[string]any)
	if !ok || config == nil {
		write(w, response{Code: 400, Message: "福袋计划预览需要 JSON 对象作为模板内容"})
		return
	}
	write(w, response{Code: 200, Data: resolveBagPlan(config)})
}
