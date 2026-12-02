package main

import (
	"strings"
	"testing"
	"time"
)

func TestScheduleMinute(t *testing.T) {
	for _, test := range []struct {
		value string
		want  int
		ok    bool
	}{
		{"00:00", 0, true},
		{"09:05", 9*60 + 5, true},
		{"23:59", 23*60 + 59, true},
		{"24:00", 0, false},
		{"9:00", 0, false},
		{"09:60", 0, false},
		{"09:00:00", 0, false},
	} {
		got, ok := scheduleMinute(test.value)
		if ok != test.ok || (ok && got != test.want) {
			t.Errorf("scheduleMinute(%q) = %d,%v, want %d,%v", test.value, got, ok, test.want, test.ok)
		}
	}
	if _, ok := scheduleMinute(900); ok {
		t.Error("scheduleMinute accepted a non-string value")
	}
}

func TestReadTaskScheduleFields(t *testing.T) {
	valid := map[string]any{
		"name":      " 早间任务 ",
		"groupIds":  []any{"A", "A", "B"},
		"startTime": "08:00",
		"endTime":   "10:00",
		"enabled":   true,
	}
	plan, err := readTaskScheduleFields(valid, nil)
	if err != nil {
		t.Fatal(err)
	}
	if plan.Name != "早间任务" || plan.StartMinute != 8*60 || plan.EndMinute != 10*60 ||
		!plan.Enabled || len(plan.GroupIDs) != 2 || plan.Execution != liveScheduleExecution {
		t.Fatalf("unexpected plan: %#v", plan)
	}
	explicitTest := map[string]any{
		"name": "旧测试计划", "groupIds": []any{"A"}, "startTime": "08:00", "endTime": "10:00", "execution": "test",
	}
	if plan, err := readTaskScheduleFields(explicitTest, nil); err != nil || plan.Execution != "test" {
		t.Fatalf("explicit test execution = %#v, %v", plan, err)
	}
	legacy := map[string]any{
		"id": "legacy-1", "name": "旧版计划", "groupIds": []any{"A"}, "templateId": "template-1",
		"startTime": "08:00", "endTime": "10:00",
	}
	if plan, ok := parseLegacySchedulePlan(legacy); !ok || plan.Execution != liveScheduleExecution {
		t.Fatalf("legacy plan execution = %#v, %v", plan, ok)
	}

	crossMidnight := map[string]any{
		"name": "跨夜任务", "groupIds": []any{"A"}, "startTime": "23:00", "endTime": "01:00",
	}
	if plan, err := readTaskScheduleFields(crossMidnight, nil); err != nil || plan.StartMinute != 23*60 || plan.EndMinute != 60 {
		t.Fatalf("cross-midnight schedule = %#v, %v", plan, err)
	}
	if !scheduleIntervalsOverlap(23*60, 60, 0, 120) || !scheduleIntervalsOverlap(23*60, 60, 22*60, 23*60+30) || scheduleIntervalsOverlap(23*60, 60, 60, 23*60) {
		t.Fatal("cross-midnight interval overlap check failed")
	}

	for _, test := range []struct {
		name   string
		values map[string]any
	}{
		{"missing group", map[string]any{"name": "任务", "startTime": "08:00", "endTime": "10:00"}},
		{"end equals start", map[string]any{"name": "任务", "groupIds": []any{"A"}, "startTime": "10:00", "endTime": "10:00"}},
		{"invalid execution", map[string]any{"name": "任务", "groupIds": []any{"A"}, "startTime": "08:00", "endTime": "10:00", "execution": "other"}},
		{"name too long", map[string]any{"name": strings.Repeat("a", 61), "groupIds": []any{"A"}, "startTime": "08:00", "endTime": "10:00"}},
	} {
		t.Run(test.name, func(t *testing.T) {
			if _, err := readTaskScheduleFields(test.values, nil); err == nil {
				t.Fatal("expected validation error")
			}
		})
	}

	if _, err := readScheduleBrowserGroupIDs(map[string]any{
		"groupIds": []any{"A"}, "browserGroupIds": []any{float64(1)},
	}); err == nil {
		t.Fatal("expected conflicting group inputs to fail")
	}
}

func TestTaskScheduleDayUsesBeijing(t *testing.T) {
	at := time.Date(2026, 1, 1, 16, 0, 0, 0, time.UTC)
	if got := taskScheduleDay(at); got != "2026-01-02" {
		t.Fatalf("taskScheduleDay = %q", got)
	}
}
