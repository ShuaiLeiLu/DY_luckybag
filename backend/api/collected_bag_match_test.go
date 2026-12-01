package main

import (
	"encoding/json"
	"strings"
	"testing"
)

func matchTestDecode(t *testing.T, raw string) map[string]any {
	t.Helper()
	decoder := json.NewDecoder(strings.NewReader(raw))
	decoder.UseNumber()
	var value map[string]any
	if err := decoder.Decode(&value); err != nil {
		t.Fatalf("decode %s: %v", raw, err)
	}
	return value
}

func matchTestCriteria(t *testing.T) collectedMatchCriteria {
	t.Helper()
	config := matchTestDecode(t, `{
		"taskType":{"value":"lottery"},
		"lotteryBagScope":{"value":"freeOnly"},
		"joinCountMode":{"value":"smart"}
	}`)
	criteria, ok := templateMatchCriteria(config, "freeOnly")
	if !ok {
		t.Fatal("smart template criteria was rejected")
	}
	return criteria
}

func matchTestRooms(now int64) []collectedMatchRoom {
	roomID := "1000001"
	freeLotteryType := 3.0
	return []collectedMatchRoom{{
		kind:      "lottery",
		WebRID:    "1000002",
		RoomID:    &roomID,
		LotteryID: "1000003",
		EndTime:   now + 120,
		Type:      &freeLotteryType,
	}}
}

func TestCollectedMatchFiltersAcceptsSmartSelectJoinCount(t *testing.T) {
	for _, sample := range []struct {
		name  string
		value string
		smart bool
	}{
		{name: "fixed", value: "false", smart: false},
		{name: "smart", value: "true", smart: true},
	} {
		t.Run(sample.name, func(t *testing.T) {
			request := matchTestDecode(t, `{
				"taskType":"lottery",
				"allowAdjustment":false,
				"order":{"mode":"totalValue","preferThousand":false},
				"filters":{
					"minRemainSeconds":40,
					"maxRemainSeconds":600,
					"smartSelectJoinCount":`+sample.value+`,
					"maxAccountsPerRoom":1,
					"fansClubOnly":false,
					"allowFansClub":false
				}
			}`)
			criteria, ok := collectedMatchFilters(request)
			if !ok {
				t.Fatalf("smartSelectJoinCount=%s was rejected", sample.value)
			}
			if criteria.smartSelectJoinCount != sample.smart {
				t.Fatalf("smartSelectJoinCount = %t, want %t", criteria.smartSelectJoinCount, sample.smart)
			}
		})
	}

	request := matchTestDecode(t, `{
		"taskType":"lottery",
		"filters":{"smartSelectJoinCount":1}
	}`)
	if _, ok := collectedMatchFilters(request); ok {
		t.Fatal("non-boolean smartSelectJoinCount was accepted")
	}

	redBag := matchTestDecode(t, `{
		"taskType":"redBag",
		"allowAdjustment":false,
		"order":{"mode":"totalValue","preferThousand":false},
		"filters":{
			"minRemainSeconds":40,
			"maxRemainSeconds":300,
			"smartSelectJoinCount":true,
			"maxAccountsPerRoom":1,
			"redBagType":1,
			"redBagSubTypes":["common_diamond","heart_diamond","like_diamond"]
		}
	}`)
	criteria, ok := collectedMatchFilters(redBag)
	if !ok || !criteria.smartSelectJoinCount {
		t.Fatalf("redBag smartSelectJoinCount was rejected: %+v", criteria)
	}
}

func TestTemplateMatchCriteriaSmartPreservesStrictFilters(t *testing.T) {
	criteria := matchTestCriteria(t)
	if !criteria.smartSelectJoinCount {
		t.Fatal("smartSelectJoinCount was not retained")
	}
	if criteria.kind != "lottery" || criteria.minRemaining != 40 || criteria.maxRemaining != 600 {
		t.Fatalf("strict filters changed: %+v", criteria)
	}
	if criteria.roomLimit != 1 {
		t.Fatalf("maxAccountsPerRoom = %d, want 1", criteria.roomLimit)
	}
	if criteria.fansClubRequired == nil || *criteria.fansClubRequired {
		t.Fatalf("freeOnly lottery scope was not preserved: %+v", criteria.fansClubRequired)
	}
}

func TestMatchCollectedBagRoomsSmartUniqueCandidate(t *testing.T) {
	input := matchTestDecode(t, `{
		"requests":[{
			"requestId":"smart-1",
			"taskType":"lottery",
			"allowAdjustment":false,
			"order":{"mode":"totalValue","preferThousand":false},
			"filters":{
				"minRemainSeconds":40,
				"maxRemainSeconds":600,
				"smartSelectJoinCount":true,
				"maxAccountsPerRoom":1,
				"fansClubOnly":false,
				"allowFansClub":false
			}
		}]
	}`)
	results, criteria, batchLimit, err := parseCollectedBagMatchRequests(input)
	if err != nil {
		t.Fatal(err)
	}
	now := int64(1_900_000_000)
	assignCollectedBagMatches(results, criteria, matchTestRooms(now), now, batchLimit)
	if len(results) != 1 {
		t.Fatalf("results = %d, want 1", len(results))
	}
	result := results[0]
	if result.Status != "STRICT_MATCH" || result.Room == nil || result.Room.WebRID != "1000002" {
		t.Fatalf("smart match result = %+v", result)
	}
}

func TestMatchCollectedBagRoomsSmartNoCandidateHasReason(t *testing.T) {
	input := matchTestDecode(t, `{
		"requests":[{
			"requestId":"smart-2",
			"taskType":"lottery",
			"allowAdjustment":false,
			"order":{"mode":"totalValue","preferThousand":false},
			"filters":{
				"minRemainSeconds":40,
				"maxRemainSeconds":600,
				"smartSelectJoinCount":true,
				"maxAccountsPerRoom":1,
				"fansClubOnly":false,
				"allowFansClub":false
			}
		}]
	}`)
	results, criteria, batchLimit, err := parseCollectedBagMatchRequests(input)
	if err != nil {
		t.Fatal(err)
	}
	now := int64(1_900_000_000)
	assignCollectedBagMatches(results, criteria, nil, now, batchLimit)
	result := results[0]
	if result.Status != "NO_MATCH" || result.Room != nil || result.Message != collectedMatchSmartPending {
		t.Fatalf("smart no-candidate result = %+v", result)
	}
}

func TestMatchCollectedBagRoomsNoCandidateHasReason(t *testing.T) {
	input := matchTestDecode(t, `{
		"requests":[{
			"requestId":"fixed-1",
			"taskType":"lottery",
			"allowAdjustment":false,
			"order":{"mode":"totalValue","preferThousand":false},
			"filters":{
				"minRemainSeconds":40,
				"maxRemainSeconds":600,
				"smartSelectJoinCount":false,
				"maxAccountsPerRoom":1,
				"fansClubOnly":false,
				"allowFansClub":false
			}
		}]
	}`)
	results, criteria, batchLimit, err := parseCollectedBagMatchRequests(input)
	if err != nil {
		t.Fatal(err)
	}
	now := int64(1_900_000_000)
	assignCollectedBagMatches(results, criteria, nil, now, batchLimit)
	result := results[0]
	if result.Status != "NO_MATCH" || result.Room != nil || result.Message != collectedMatchNoCandidate {
		t.Fatalf("no-candidate result = %+v", result)
	}
}

func TestAssignTaskRoomSmartUniqueCandidate(t *testing.T) {
	criteria := matchTestCriteria(t)
	now := int64(1_900_000_000)
	result := matchTaskRoom(criteria, matchTestRooms(now), nil, now)
	if result.Status != "STRICT_MATCH" || result.Room == nil || result.Room.WebRID != "1000002" {
		t.Fatalf("smart task-room result = %+v", result)
	}
}

func TestAssignTaskRoomSmartNoCandidateHasReason(t *testing.T) {
	criteria := matchTestCriteria(t)
	now := int64(1_900_000_000)
	result := matchTaskRoom(criteria, matchTestRooms(now), []string{"1000003"}, now)
	if result.Status != "NO_MATCH" || result.Room != nil || result.Message != collectedMatchSmartPending {
		t.Fatalf("smart task-room no-candidate result = %+v", result)
	}
}
