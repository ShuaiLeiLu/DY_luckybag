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

func TestMatchOrderingSelectsFromMultipleCandidatesAndDerivesHitRate(t *testing.T) {
	now := int64(1_900_000_000)
	roomID1, roomID2 := "1000001", "1000011"
	freeType := 3.0
	luckySmall, joinSmall, prizeSmall, avgSmall := int64(5), int64(50), int64(50), int64(10)
	luckyThousand, joinThousand, prizeThousand, avgThousand := int64(10), int64(100), int64(1200), int64(120)
	rooms := []collectedMatchRoom{
		{
			kind: "lottery", WebRID: "1000002", RoomID: &roomID1, LotteryID: "1000003", EndTime: now + 100,
			Type: &freeType, LuckyCount: &luckySmall, JoinTotal: &joinSmall, Average: &avgSmall,
			collectedRedBagMetrics: collectedRedBagMetrics{PrizeCount: &prizeSmall},
		},
		{
			kind: "lottery", WebRID: "1000012", RoomID: &roomID2, LotteryID: "1000013", EndTime: now + 110,
			Type: &freeType, LuckyCount: &luckyThousand, JoinTotal: &joinThousand, Average: &avgThousand,
			collectedRedBagMetrics: collectedRedBagMetrics{PrizeCount: &prizeThousand},
		},
		// Incomplete row must not poison valid candidates.
		{
			kind: "lottery", WebRID: "1000099", LotteryID: "1000098", EndTime: now + 90, Type: &freeType,
		},
	}

	input := matchTestDecode(t, `{
		"requests":[
			{"requestId":"first","taskType":"lottery","order":{"mode":"totalValue","preferThousand":true},"filters":{"minHitRate":0.05,"maxAccountsPerRoom":1}},
			{"requestId":"second","taskType":"lottery","order":{"mode":"totalValue","preferThousand":false},"filters":{"minHitRate":0.05,"maxAccountsPerRoom":1}}
		]
	}`)
	results, criteria, limit, err := parseCollectedBagMatchRequests(input)
	if err != nil {
		t.Fatalf("parse batch: %v", err)
	}
	assignCollectedBagMatches(results, criteria, rooms, now, limit)
	if results[0].Status != "STRICT_MATCH" || results[0].Room == nil || results[0].Room.LotteryID != "1000013" {
		t.Fatalf("first request (preferThousand) = %+v, want 1000013", results[0])
	}
	if results[1].Status != "STRICT_MATCH" || results[1].Room == nil || results[1].Room.LotteryID != "1000003" {
		t.Fatalf("second request (remaining room) = %+v, want 1000003", results[1])
	}

	// Built-in small/large range & free/paid package size criteria
	smallCfg := matchTestDecode(t, `{"taskType":{"value":"lottery"},"lotteryBagScope":{"value":"freeOnly"},"lotteryRange":{"value":"small"},"hitRate":{"enabled":true,"value":0.05},"smallMiniMumPackageSize":{"enabled":true,"free":4,"paid":9}}`)
	smallCriteria, ok := templateMatchCriteria(smallCfg, "freeOnly")
	if !ok {
		t.Fatal("small preset criteria rejected")
	}
	if got := matchTaskRoom(smallCriteria, rooms, nil, now); got.Status != "STRICT_MATCH" || got.Room == nil || got.Room.LotteryID != "1000003" {
		t.Fatalf("small lotteryRange match = %+v, want 1000003", got)
	}

	// Adjustment fallback when strict average filter excludes candidates
	adjCfg := matchTestDecode(t, `{"taskType":{"value":"lottery"},"lotteryBagScope":{"value":"freeOnly"},"lotteryRange":{"value":"custom"},"minAverageDiamond":{"value":500},"maxAverageDiamond":{"value":900},"allowAdjustment":{"enabled":true}}`)
	adjCriteria, ok := templateMatchCriteria(adjCfg, "freeOnly")
	if !ok {
		t.Fatal("adjustment criteria rejected")
	}
	if got := matchTaskRoom(adjCriteria, rooms[:2], nil, now); got.Status != "ADJUSTED_MATCH" || got.Room == nil {
		t.Fatalf("adjusted match = %+v, want ADJUSTED_MATCH", got)
	}

	// Invalid template criteria (inverted bounds / negative limit) are rejected directly by criteria.valid()
	badLottery := matchTestDecode(t, `{"taskType":{"value":"lottery"},"lotteryBagScope":{"value":"freeOnly"},"smallRemainTimeSeconds":{"enabled":true},"smallRemainMinTimeSeconds":{"value":200},"smallRemainMaxTimeSeconds":{"value":100}}`)
	if _, ok := templateMatchCriteria(badLottery, "freeOnly"); ok {
		t.Fatal("inverted lottery remain bounds must be rejected")
	}
	badRedBag := matchTestDecode(t, `{"taskType":{"value":"redBag"},"redBagRange":{"value":"diamond"},"redBagTotalDiamonds":{"enabled":true,"value":100,"max":50}}`)
	if _, ok := templateMatchCriteria(badRedBag, ""); ok {
		t.Fatal("inverted redBag total diamond bounds must be rejected")
	}
	redCfg := matchTestDecode(t, `{"taskType":{"value":"redBag"},"redBagRange":{"value":"diamond"},"selectLiveRoom":{"value":2},"joinCountMode":{"value":"smart"},"priorityOneThousand":{"enabled":true},"redBagSingleAverageFilter":{"enabled":true,"value":5,"max":50}}`)
	redCriteria, ok := templateMatchCriteria(redCfg, "")
	if !ok || redCriteria.orderMode != "random" || !redCriteria.smartSelectJoinCount || !redCriteria.preferThousand ||
		redCriteria.minRemaining != defaultRedBagMinRemainSeconds || redCriteria.maxRemaining != defaultRedBagMaxRemainSeconds ||
		redCriteria.redBag.minAverage == nil || *redCriteria.redBag.minAverage != 5 || redCriteria.redBag.maxAverage == nil || *redCriteria.redBag.maxAverage != 50 {
		t.Fatalf("unexpected direct redBag criteria: %+v ok=%v", redCriteria, ok)
	}
}
