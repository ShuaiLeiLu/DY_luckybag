package main

import (
	"math"
	"math/rand/v2"
)

type bagRoundState struct {
	Slot      *string `json:"bagSlot"`
	Cursor    int64   `json:"bagSlotCursor"`
	Seed      int64   `json:"bagSlotSeed"`
	FreeTime  int64   `json:"bagFreeRunTime"`
	PaidTime  int64   `json:"bagPaidRunTime"`
	FreeCount int64   `json:"bagFreeCount"`
	PaidCount int64   `json:"bagPaidCount"`
}

type bagRoundDecision struct {
	Phase    string  `json:"phase"`
	Slot     *string `json:"slot"`
	Finished bool    `json:"finished"`
	Reason   *string `json:"reason"`
	LastSlot *string `json:"lastSlot"`
	Switched bool    `json:"switched"`
}

type bagRoundResult struct {
	Round bagRoundDecision `json:"round"`
	State bagRoundState    `json:"state"`
}

func newBagRound() bagRoundState {
	seed := int64(rand.Float64() * (math.MaxUint32 - 1))
	return bagRoundState{Seed: max(1, seed)}
}

func bagRoundCursorStep(mix bagMix, cursor int64) int64 {
	if mix.Strategy != "pattern" || len(mix.Pattern) == 0 {
		return 1
	}
	length := int64(len(mix.Pattern))
	start := cursor % length
	step := int64(1)
	for step < length && mix.Pattern[(start+step)%length] == mix.Pattern[start] {
		step++
	}
	return step
}

func (budget *bagBudget) forSlot(paid bool) *float64 {
	if budget == nil {
		return nil
	}
	if paid {
		return budget.Paid
	}
	return budget.Free
}

func bagRoundLimit(plan bagPlan, paid bool, elapsed, count int64) string {
	if limit := plan.Time.forSlot(paid); limit != nil && float64(elapsed) >= *limit {
		return "duration"
	}
	if limit := plan.Count.forSlot(paid); limit != nil && float64(count) >= *limit {
		return "participation"
	}
	return ""
}

func bagRatioDraw(cursor int64, seed uint32) float64 {
	// Preserve the original JavaScript multiplication before 32-bit truncation.
	cursorProduct := (float64(uint32(cursor)) + 1) * 2654435761
	hash := uint32(uint64(cursorProduct)) ^ seed
	hash = (hash ^ (hash >> 15)) * 2246822507
	hash = (hash ^ (hash >> 13)) * 3266489909
	hash ^= hash >> 16
	value := hash + 0x6d2b79f5
	value = (value ^ (value >> 15)) * (value | 1)
	value ^= value + (value^(value>>7))*(value|61)
	return float64(value^(value>>14)) / (1 << 32)
}

func remainingBagCount(limit *float64, used int64) float64 {
	if limit == nil {
		return 0
	}
	return max(0, math.Round(*limit-float64(used)))
}

func pickBagRoundSlot(plan bagPlan, state bagRoundState, seed uint32) string {
	free := plan.FreeChecked && bagRoundLimit(plan, false, state.FreeTime, state.FreeCount) == ""
	paid := plan.PaidChecked && bagRoundLimit(plan, true, state.PaidTime, state.PaidCount) == ""
	if !free && !paid {
		return ""
	}
	if !free {
		return "paid"
	}
	if !paid {
		return "free"
	}
	switch plan.Mix.Strategy {
	case "paidFirst":
		return "paid"
	case "pattern":
		return plan.Mix.Pattern[state.Cursor%int64(len(plan.Mix.Pattern))]
	case "ratio":
		freeWeight := remainingBagCount(plan.Count.forSlot(false), state.FreeCount)
		paidWeight := remainingBagCount(plan.Count.forSlot(true), state.PaidCount)
		if freeWeight+paidWeight == 0 {
			freeWeight, paidWeight = 1, 1
			if plan.Mix.Free != nil {
				freeWeight = *plan.Mix.Free
			}
			if plan.Mix.Paid != nil {
				paidWeight = *plan.Mix.Paid
			}
		}
		if bagRatioDraw(state.Cursor, seed)*(freeWeight+paidWeight) < paidWeight {
			return "paid"
		}
	}
	return "free"
}

func evaluateBagRound(plan bagPlan, state bagRoundState, cycleTime, cycleCount int64) bagRoundResult {
	// The original draw uses zero on wraparound and saves one as the next seed.
	seed := max(state.Seed, 1) % math.MaxUint32
	state.Seed = max(seed, 1)
	if plan.Time == nil && plan.Count == nil {
		phase := "free"
		if !plan.FreeChecked {
			phase = "paid"
		}
		state.Slot = &phase
		return bagRoundResult{Round: bagRoundDecision{Phase: phase, Slot: &phase}, State: state}
	}
	var previous, reason string
	decision := bagRoundDecision{Phase: "free"}
	if state.Slot != nil {
		previous = *state.Slot
		paid := previous == "paid"
		eligible := plan.FreeChecked
		elapsed, count := &state.FreeTime, &state.FreeCount
		otherTime, otherCount := state.PaidTime, state.PaidCount
		if paid {
			eligible = plan.PaidChecked
			elapsed, count = &state.PaidTime, &state.PaidCount
			otherTime, otherCount = state.FreeTime, state.FreeCount
		}
		usageTime := max(*elapsed, cycleTime-otherTime)
		usageCount := max(*count, cycleCount-otherCount)
		step := bagRoundCursorStep(plan.Mix, state.Cursor)
		rotates := plan.Mix.Strategy == "ratio" || plan.Mix.Strategy == "pattern"
		if eligible {
			reason = bagRoundLimit(plan, paid, usageTime, usageCount)
			if reason == "" && (!rotates || usageCount-*count < step) {
				decision.Phase, decision.Slot = previous, state.Slot
				return bagRoundResult{Round: decision, State: state}
			}
		}
		*elapsed, *count = usageTime, usageCount
		decision.Phase, decision.LastSlot = previous, state.Slot
		state.Cursor += step
	}
	next := pickBagRoundSlot(plan, state, uint32(seed))
	decision.Switched = next != previous
	decision.Finished = next == ""
	if decision.Finished {
		if reason == "" {
			reason = "participation"
			if plan.Time != nil {
				reason = "duration"
			}
		}
	} else {
		decision.Phase, decision.Slot = next, &next
	}
	if reason != "" {
		decision.Reason = &reason
	}
	state.Slot = decision.Slot
	return bagRoundResult{Round: decision, State: state}
}

func bagRoundRequestScope(plan bagPlan, slot *string) string {
	if plan.Scope != "all" || (plan.Time == nil && plan.Count == nil) {
		return plan.Scope
	}
	if slot != nil && *slot == "paid" {
		return "fansClubOnly"
	}
	return "freeOnly"
}
