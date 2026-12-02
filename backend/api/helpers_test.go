package main

import (
	"encoding/json"
	"math"
	"testing"
)

func TestNumericHelpers(t *testing.T) {
	if got, ok := readID(json.Number("42")); !ok || got != 42 {
		t.Fatalf("readID(42) = (%d, %v)", got, ok)
	}
	if _, ok := readID(json.Number("0")); ok {
		t.Fatal("readID(0) must be false")
	}
	if got, ok := readNonnegativeCount("0"); !ok || got != 0 {
		t.Fatalf("readNonnegativeCount(\"0\") = (%d, %v)", got, ok)
	}
	if _, ok := readNonnegativeCount("-1"); ok {
		t.Fatal("readNonnegativeCount(-1) must be false")
	}
	for _, tc := range []struct {
		in   any
		want float64
		ok   bool
	}{
		{json.Number("12.5"), 12.5, true},
		{float64(0), 0, true},
		{int64(7), 7, true},
		{int(3), 3, true},
		{json.Number("-1"), 0, false},
		{math.NaN(), 0, false},
		{math.Inf(1), 0, false},
		{"12.5", 0, false},
	} {
		got, ok := readNonnegativeFloat(tc.in)
		if ok != tc.ok || (ok && got != tc.want) {
			t.Errorf("readNonnegativeFloat(%#v) = (%v, %v), want (%v, %v)", tc.in, got, ok, tc.want, tc.ok)
		}
	}
	if bagJSONTruthy(float64(0)) || bagJSONTruthy(int(0)) || bagJSONTruthy(int64(0)) || bagJSONTruthy(math.NaN()) {
		t.Fatal("zero or NaN numeric values must be falsy in bagJSONTruthy")
	}
	if !bagJSONTruthy(float64(1.5)) || !bagJSONTruthy(int(1)) || !bagJSONTruthy(json.Number("2")) {
		t.Fatal("nonzero numeric values must be truthy in bagJSONTruthy")
	}
}
