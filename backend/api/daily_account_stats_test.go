package main

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestDailyNumericExpressionConsistency(t *testing.T) {
	exprs := dailyStatisticsSelectExprs()
	if len(exprs) != 2*len(dailyFields) {
		t.Fatalf("dailyStatisticsSelectExprs len = %d, want %d", len(exprs), 2*len(dailyFields))
	}
	for i, field := range dailyFields {
		observed := dailyNumericObserved(field)
		if !strings.Contains(observed, numericTextPattern) {
			t.Errorf("dailyNumericObserved(%q) = %q does not use canonical pattern", field, observed)
		}
		if !strings.Contains(exprs[2*i], observed) || !strings.Contains(exprs[2*i+1], observed) {
			t.Errorf("statistics expr for %q does not share canonical dailyNumericObserved", field)
		}
		if !strings.Contains(dailyNumericExpr(field), observed) {
			t.Errorf("dailyNumericExpr(%q) does not share canonical dailyNumericObserved", field)
		}
	}
}

func TestReadHistoryPageSize(t *testing.T) {
	got, err := readHistoryPageSize(map[string]any{})
	if err != nil || got != historyPageSize {
		t.Fatalf("default pageSize = (%d, %v), want (%d, nil)", got, err, historyPageSize)
	}
	for _, allowed := range []int64{10, 20, 25, 50, 100} {
		got, err := readHistoryPageSize(map[string]any{"pageSize": allowed})
		if err != nil || got != allowed {
			t.Errorf("pageSize %d = (%d, %v)", allowed, got, err)
		}
	}
	if got, err := readHistoryPageSize(map[string]any{"pageSize": json.Number("50")}); err != nil || got != 50 {
		t.Errorf("json.Number pageSize 50 = (%d, %v)", got, err)
	}
	if _, err := readHistoryPageSize(map[string]any{"pageSize": 15}); err == nil {
		t.Fatal("expected error for unsupported pageSize 15")
	}
}
