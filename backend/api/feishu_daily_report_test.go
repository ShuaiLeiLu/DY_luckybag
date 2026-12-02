package main

import (
	"testing"
	"time"
)

func TestFeishuDailyBoundsAcrossMonthInBeijing(t *testing.T) {
	now := time.Date(2026, 1, 31, 16, 0, 0, 0, time.UTC)
	for _, test := range []struct{ selection, from, until string }{
		{"today", "2026-02-01", "2026-02-02"},
		{"yesterday", "2026-01-31", "2026-02-01"},
		{"last3Days", "2026-01-30", "2026-02-02"},
		{"last7Days", "2026-01-26", "2026-02-02"},
		{"old-invalid-selection", "2026-02-01", "2026-02-02"},
	} {
		t.Run(test.selection, func(t *testing.T) {
			start, end, _ := feishuDailyBounds(now, test.selection)
			wantStart, _ := time.ParseInLocation(time.DateOnly, test.from, beijingZone)
			wantEnd, _ := time.ParseInLocation(time.DateOnly, test.until, beijingZone)
			if !start.Equal(wantStart) || !end.Equal(wantEnd) {
				t.Fatalf("got [%s, %s), want [%s, %s)", start, end, wantStart, wantEnd)
			}
		})
	}
}
