package main

import (
	"encoding/json"
	"testing"
)

func TestReadOnlineCount(t *testing.T) {
	tests := []struct {
		name  string
		value any
		want  int64
		ok    bool
	}{
		{"zero", json.Number("0"), 0, true},
		{"positive", json.Number("123"), 123, true},
		{"float integral", float64(123), 123, true},
		{"negative", json.Number("-1"), 0, false},
		{"fraction", json.Number("1.2"), 0, false},
		{"string", "123", 0, false},
	}
	for _, test := range tests {
		got, ok := readOnlineCount(test.value)
		if got != test.want || ok != test.ok {
			t.Errorf("%s: readOnlineCount(%v) = (%d, %v), want (%d, %v)", test.name, test.value, got, ok, test.want, test.ok)
		}
	}
}

func TestOnlineRefreshConcurrency(t *testing.T) {
	tests := []struct {
		value any
		want  int
		ok    bool
	}{
		{json.Number("0"), 0, false},
		{json.Number("-1"), 0, false},
		{json.Number("1"), 1, true},
		{json.Number("4.9"), 4, true},
		{json.Number("50"), 20, true},
		{"4", 0, false},
	}
	for _, test := range tests {
		got, ok := onlineRefreshConcurrency(test.value)
		if got != test.want || ok != test.ok {
			t.Errorf("onlineRefreshConcurrency(%v) = (%d, %v), want (%d, %v)", test.value, got, ok, test.want, test.ok)
		}
	}
}
