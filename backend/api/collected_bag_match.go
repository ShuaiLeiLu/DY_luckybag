package main

import (
	"cmp"
	"context"
	"errors"
	"math"
	"math/rand/v2"
	"net/http"
	"slices"
	"time"
)

type collectedMatchCriteria struct {
	kind                 string
	minRemaining         float64
	maxRemaining         float64
	maxOnline            *float64
	minLucky             *float64
	minHitRate           *float64
	minAverage           *float64
	maxAverage           *float64
	fansClubRequired     *bool
	roomLimit            int64
	allowAdjustment      bool
	smartSelectJoinCount bool
	orderMode            string
	preferThousand       bool
	redBag               collectedRedBagCriteria
}

type collectedMatchRoom struct {
	kind        string
	WebRID      string   `json:"webRid"`
	RoomID      *string  `json:"roomId,omitempty"`
	LotteryID   string   `json:"lotteryId,omitempty"`
	RedBagID    string   `json:"redBagId,omitempty"`
	EndTime     int64    `json:"endTime"`
	OnlineTotal *int64   `json:"onlineTotal,omitempty"`
	LuckyCount  *int64   `json:"luckyCount,omitempty"`
	Type        *float64 `json:"type,omitempty"`
	HitRate     *float64 `json:"hitRate,omitempty"`
	JoinTotal   *int64   `json:"joinTotal,omitempty"`
	Average     *int64   `json:"average,omitempty"`
	LotteryName string   `json:"lotteryName,omitempty"`
	PrizeType   *int64   `json:"lotteryType,omitempty"`
	StartTime   *int64   `json:"startTime,omitempty"`
	Conditions  string   `json:"conditions,omitempty"`
	collectedRedBagMetrics
}

const fansClubLotteryType = 8
const collectedMatchMissingDetails = "活动详情缺少本次筛选所需数据"
const collectedMatchNoCandidate = "暂无符合条件的直播间"
const collectedMatchSmartPending = "暂无严格匹配候选，智能进房人数规则待验证"

type collectedMatchResult struct {
	RequestID string              `json:"requestId"`
	Status    string              `json:"status"`
	Room      *collectedMatchRoom `json:"room,omitempty"`
	Message   string              `json:"message,omitempty"`
}

func (room *collectedMatchRoom) effectiveHitRate() *float64 {
	if room.HitRate != nil {
		return room.HitRate
	}
	if room.LuckyCount == nil || room.JoinTotal == nil {
		return nil
	}
	rate := 0.0
	if *room.LuckyCount > 0 {
		if *room.JoinTotal <= 0 {
			rate = 1.0
		} else {
			rate = min(1.0, float64(*room.LuckyCount)/float64(*room.JoinTotal))
		}
	}
	return &rate
}

func (room *collectedMatchRoom) effectiveLotteryAverage() *float64 {
	if room.Average != nil {
		avg := float64(*room.Average)
		return &avg
	}
	if room.PrizeCount == nil || room.LuckyCount == nil {
		return nil
	}
	avg := 0.0
	if *room.PrizeCount > 0 && *room.LuckyCount > 0 {
		avg = float64(*room.PrizeCount) / float64(*room.LuckyCount)
	}
	return &avg
}

func defaultCollectedMatchCriteria(kind string) collectedMatchCriteria {
	criteria := collectedMatchCriteria{
		kind:         kind,
		minRemaining: defaultLotteryMinRemainSeconds,
		maxRemaining: defaultLotteryMaxRemainSeconds,
		roomLimit:    1,
		orderMode:    "totalValue",
	}
	if kind == "redBag" {
		criteria.minRemaining = defaultRedBagMinRemainSeconds
		criteria.maxRemaining = defaultRedBagMaxRemainSeconds
	}
	return criteria
}

func validOptionalNonnegative(value *float64) bool {
	return value == nil || (!math.IsNaN(*value) && !math.IsInf(*value, 0) && *value >= 0)
}

func (criteria collectedMatchCriteria) valid() bool {
	if (criteria.kind != "lottery" && criteria.kind != "redBag") ||
		criteria.roomLimit <= 0 ||
		(criteria.orderMode != "random" && criteria.orderMode != "totalValue") {
		return false
	}
	if math.IsNaN(criteria.minRemaining) || math.IsInf(criteria.minRemaining, 0) || criteria.minRemaining < 0 ||
		math.IsNaN(criteria.maxRemaining) || math.IsInf(criteria.maxRemaining, 0) || criteria.maxRemaining < 0 ||
		criteria.minRemaining > criteria.maxRemaining {
		return false
	}
	if !validOptionalNonnegative(criteria.maxOnline) ||
		!validOptionalNonnegative(criteria.minLucky) ||
		!validOptionalNonnegative(criteria.minHitRate) ||
		!validOptionalNonnegative(criteria.minAverage) ||
		!validOptionalNonnegative(criteria.maxAverage) {
		return false
	}
	if criteria.minAverage != nil && criteria.maxAverage != nil && *criteria.minAverage > *criteria.maxAverage {
		return false
	}
	return criteria.kind != "redBag" || criteria.redBag.valid()
}

func collectedMatchFilters(request map[string]any) (collectedMatchCriteria, bool) {
	kind, _ := request["taskType"].(string)
	criteria := defaultCollectedMatchCriteria(kind)
	if kind != "lottery" && kind != "redBag" {
		return criteria, false
	}
	if adjustment := request["allowAdjustment"]; adjustment != nil {
		var ok bool
		criteria.allowAdjustment, ok = adjustment.(bool)
		if !ok {
			return criteria, false
		}
	}
	order, validOrder := request["order"].(map[string]any)
	if request["order"] != nil && !validOrder {
		return criteria, false
	}
	for name, value := range order {
		switch name {
		case "mode":
			mode, ok := value.(string)
			if !ok || (mode != "random" && mode != "totalValue") {
				return criteria, false
			}
			criteria.orderMode = mode
		case "preferThousand":
			prefer, ok := value.(bool)
			if !ok {
				return criteria, false
			}
			criteria.preferThousand = prefer
		default:
			return criteria, false
		}
	}
	filters, validFilters := request["filters"].(map[string]any)
	if request["filters"] != nil && !validFilters {
		return criteria, false
	}
	fansClubOnly, allowFansClub := false, true
	for name, value := range filters {
		switch name {
		case "minRemainSeconds", "maxRemainSeconds", "maxOnlineTotal", "minLuckyCount", "minHitRate":
			if kind == "redBag" && name != "minRemainSeconds" && name != "maxRemainSeconds" {
				return criteria, false
			}
			limit, ok := readNonnegativeFloat(value)
			if !ok {
				return criteria, false
			}
			switch name {
			case "minRemainSeconds":
				criteria.minRemaining = limit
			case "maxRemainSeconds":
				criteria.maxRemaining = limit
			case "maxOnlineTotal":
				criteria.maxOnline = &limit
			case "minLuckyCount":
				criteria.minLucky = &limit
			case "minHitRate":
				criteria.minHitRate = &limit
			}
		case "minAverageDiamond", "maxAverageDiamond":
			if kind == "redBag" {
				if !criteria.redBag.readFilter(name, value) {
					return criteria, false
				}
				continue
			}
			limit, ok := readNonnegativeFloat(value)
			if !ok {
				return criteria, false
			}
			if name == "minAverageDiamond" {
				criteria.minAverage = &limit
			} else {
				criteria.maxAverage = &limit
			}
		case "maxAccountsPerRoom":
			limit, ok := readID(value)
			if !ok {
				return criteria, false
			}
			criteria.roomLimit = limit
		case "smartSelectJoinCount":
			var ok bool
			criteria.smartSelectJoinCount, ok = value.(bool)
			if !ok {
				return criteria, false
			}
		case "fansClubOnly":
			var ok bool
			fansClubOnly, ok = value.(bool)
			if !ok || kind != "lottery" {
				return criteria, false
			}
		case "allowFansClub":
			var ok bool
			allowFansClub, ok = value.(bool)
			if !ok || kind != "lottery" {
				return criteria, false
			}
		default:
			if kind != "redBag" || !criteria.redBag.readFilter(name, value) {
				return criteria, false
			}
		}
	}
	if fansClubOnly && allowFansClub && filters["allowFansClub"] != nil {
		return criteria, false
	}
	if fansClubOnly || !allowFansClub {
		criteria.fansClubRequired = &fansClubOnly
	}
	return criteria, criteria.valid()
}

func (criteria collectedMatchCriteria) includesLottery(room *collectedMatchRoom) (eligible, known bool) {
	hitRate := room.effectiveHitRate()
	avg := room.effectiveLotteryAverage()
	if (criteria.maxOnline != nil && room.OnlineTotal != nil && float64(*room.OnlineTotal) > *criteria.maxOnline) ||
		(criteria.minLucky != nil && room.LuckyCount != nil && float64(*room.LuckyCount) < *criteria.minLucky) ||
		(criteria.minHitRate != nil && hitRate != nil && *hitRate < *criteria.minHitRate) ||
		(criteria.minAverage != nil && avg != nil && *avg < *criteria.minAverage) ||
		(criteria.maxAverage != nil && avg != nil && *avg > *criteria.maxAverage) ||
		(criteria.fansClubRequired != nil && room.Type != nil && (*room.Type == fansClubLotteryType) != *criteria.fansClubRequired) {
		return false, true
	}
	return true, (criteria.maxOnline == nil || room.OnlineTotal != nil) &&
		(criteria.minLucky == nil || room.LuckyCount != nil) &&
		(criteria.minHitRate == nil || hitRate != nil) &&
		((criteria.minAverage == nil && criteria.maxAverage == nil) || avg != nil) &&
		(criteria.fansClubRequired == nil || room.Type != nil)
}

func (criteria collectedMatchCriteria) includesAdjustedCore(room *collectedMatchRoom) bool {
	if room.kind == "redBag" {
		return room.Type != nil && room.SubType != "" &&
			(criteria.redBag.kind == 0 || float64(criteria.redBag.kind) == *room.Type) &&
			slices.Contains(criteria.redBag.subtypes, room.SubType)
	}
	if criteria.fansClubRequired != nil {
		return room.Type != nil && (*room.Type == fansClubLotteryType) == *criteria.fansClubRequired
	}
	return true
}

func roomTotalValue(room *collectedMatchRoom) int64 {
	if room.PrizeCount != nil {
		return *room.PrizeCount
	}
	return 0
}

func roomSortHitRate(room *collectedMatchRoom) float64 {
	if rate := room.effectiveHitRate(); rate != nil {
		return *rate
	}
	return -1
}

func roomSortAverage(room *collectedMatchRoom) float64 {
	if room.kind == "redBag" {
		if room.AverageDiamond != nil {
			return *room.AverageDiamond
		}
		return -1
	}
	if avg := room.effectiveLotteryAverage(); avg != nil {
		return *avg
	}
	return -1
}

func roomActivityID(room *collectedMatchRoom) string {
	if room.kind == "redBag" {
		return room.RedBagID
	}
	return room.LotteryID
}

func (criteria collectedMatchCriteria) pickCandidate(candidates []*collectedMatchRoom) *collectedMatchRoom {
	if len(candidates) == 0 {
		return nil
	}
	if len(candidates) == 1 {
		return candidates[0]
	}
	pool := slices.Clone(candidates)
	if criteria.preferThousand {
		thousand := make([]*collectedMatchRoom, 0, len(pool))
		for _, room := range pool {
			if roomTotalValue(room) >= 1000 {
				thousand = append(thousand, room)
			}
		}
		if len(thousand) > 0 {
			pool = thousand
		}
	}
	if len(pool) == 1 {
		return pool[0]
	}
	if criteria.orderMode == "random" {
		return pool[rand.IntN(len(pool))]
	}
	slices.SortStableFunc(pool, func(first, second *collectedMatchRoom) int {
		if diff := cmp.Compare(roomTotalValue(second), roomTotalValue(first)); diff != 0 {
			return diff
		}
		if diff := cmp.Compare(roomSortHitRate(second), roomSortHitRate(first)); diff != 0 {
			return diff
		}
		if diff := cmp.Compare(roomSortAverage(second), roomSortAverage(first)); diff != 0 {
			return diff
		}
		if diff := cmp.Compare(first.EndTime, second.EndTime); diff != 0 {
			return diff
		}
		return cmp.Compare(roomActivityID(first), roomActivityID(second))
	})
	return pool[0]
}

func (criteria collectedMatchCriteria) matchResultWithUsage(rooms []collectedMatchRoom, now int64, canUse func(string) bool) collectedMatchResult {
	var allStrict, available []*collectedMatchRoom
	uncertain := false
	for i := range rooms {
		room := &rooms[i]
		remaining := float64(room.EndTime - now)
		if room.kind != criteria.kind || remaining < criteria.minRemaining || remaining > criteria.maxRemaining {
			continue
		}
		var eligible, known bool
		if room.kind == "redBag" {
			eligible, known = criteria.redBag.includes(room)
		} else {
			eligible, known = criteria.includesLottery(room)
		}
		if !eligible {
			continue
		}
		if !known {
			uncertain = true
			continue
		}
		allStrict = append(allStrict, room)
		if canUse == nil || canUse(room.WebRID) {
			available = append(available, room)
		}
	}
	if len(available) > 0 {
		return collectedMatchResult{Status: "STRICT_MATCH", Room: criteria.pickCandidate(available)}
	}
	if len(allStrict) == 0 && uncertain {
		return collectedMatchResult{Status: "NO_MATCH", Message: collectedMatchMissingDetails}
	}
	if len(allStrict) == 0 && criteria.allowAdjustment {
		minAdjusted := min(criteria.minRemaining, 25.0)
		maxAdjusted := max(criteria.maxRemaining, 600.0)
		var adjusted []*collectedMatchRoom
		for i := range rooms {
			room := &rooms[i]
			remaining := float64(room.EndTime - now)
			if room.kind != criteria.kind || remaining < minAdjusted || remaining > maxAdjusted {
				continue
			}
			if !criteria.includesAdjustedCore(room) {
				continue
			}
			if canUse == nil || canUse(room.WebRID) {
				adjusted = append(adjusted, room)
			}
		}
		if len(adjusted) > 0 {
			return collectedMatchResult{Status: "ADJUSTED_MATCH", Room: criteria.pickCandidate(adjusted)}
		}
	}
	message := collectedMatchNoCandidate
	if criteria.smartSelectJoinCount && len(allStrict) == 0 {
		message = collectedMatchSmartPending
	}
	return collectedMatchResult{Status: "NO_MATCH", Message: message}
}

func (criteria collectedMatchCriteria) matchResult(rooms []collectedMatchRoom, now int64) collectedMatchResult {
	return criteria.matchResultWithUsage(rooms, now, nil)
}

func parseCollectedBagMatchRequests(input map[string]any) ([]collectedMatchResult, []collectedMatchCriteria, int64, error) {
	requests, ok := input["requests"].([]any)
	if !ok {
		return nil, nil, 0, errors.New("requests 必须是匹配请求数组")
	}
	batchLimit := int64(0)
	if input["maxAccountsPerRoom"] != nil {
		batchLimit, ok = readID(input["maxAccountsPerRoom"])
		if !ok {
			return nil, nil, 0, errors.New("maxAccountsPerRoom 必须是正整数")
		}
	}
	results := make([]collectedMatchResult, len(requests))
	criteria := make([]collectedMatchCriteria, len(requests))
	seen := make(map[string]bool, len(requests))
	for i, value := range requests {
		request, _ := value.(map[string]any)
		id, validID := request["requestId"].(string)
		if !validID || id == "" || !historyText(id, 120) || seen[id] {
			return nil, nil, 0, errors.New("每条匹配请求需要唯一的 requestId")
		}
		seen[id] = true
		results[i].RequestID = id
		criteria[i], ok = collectedMatchFilters(request)
		if !ok {
			results[i].Status, results[i].Message = "ERROR", "本机暂不能判定该匹配条件"
		}
	}
	return results, criteria, batchLimit, nil
}

func assignCollectedBagMatches(results []collectedMatchResult, criteria []collectedMatchCriteria, rooms []collectedMatchRoom, now, batchLimit int64) {
	type roomUse struct{ count, limit int64 }
	usage := make(map[string]roomUse)
	for i := range results {
		result := &results[i]
		if result.Status != "" {
			continue
		}
		effectiveLimit := func(webRID string) int64 {
			limit := criteria[i].roomLimit
			if batchLimit > 0 {
				limit = min(limit, batchLimit)
			}
			if use := usage[webRID]; use.limit > 0 {
				limit = min(limit, use.limit)
			}
			return limit
		}
		matched := criteria[i].matchResultWithUsage(rooms, now, func(webRID string) bool {
			return usage[webRID].count < effectiveLimit(webRID)
		})
		matched.RequestID = result.RequestID
		*result = matched
		if result.Room == nil {
			continue
		}
		limit := effectiveLimit(result.Room.WebRID)
		usage[result.Room.WebRID] = roomUse{count: usage[result.Room.WebRID].count + 1, limit: limit}
	}
}

func (s *server) matchCollectedBagRooms(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	results, criteria, batchLimit, err := parseCollectedBagMatchRequests(input)
	if err != nil {
		write(w, response{Code: 400, Message: err.Error()})
		return
	}

	now := time.Now().Unix()
	rooms, err := readCollectedMatchRooms(r.Context(), s.db, currentUser(r).UserID, now)
	if err != nil {
		serverError(w, err)
		return
	}
	assignCollectedBagMatches(results, criteria, rooms, now, batchLimit)
	write(w, response{Code: 200, Data: map[string]any{"results": results}})
}

func readCollectedMatchRooms(ctx context.Context, db liveLotteryQueryer, owner, now int64) ([]collectedMatchRoom, error) {
	rows, err := db.Query(ctx, `select kind,web_rid,room_id,activity_id,end_time,online_total,lucky_count,lottery_type,hit_rate,lottery_metrics,red_bag
		from collected_bag_rooms where user_id=$1 and end_time>$2`, owner, now)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var rooms []collectedMatchRoom
	for rows.Next() {
		var room collectedMatchRoom
		var activityID string
		var lottery *collectedLotteryDetails
		var redBag *collectedRedBagDetails
		if err := rows.Scan(&room.kind, &room.WebRID, &room.RoomID, &activityID, &room.EndTime, &room.OnlineTotal, &room.LuckyCount,
			&room.Type, &room.HitRate, &lottery, &redBag); err != nil {
			return nil, err
		}
		if room.kind == "redBag" {
			room.RedBagID = activityID
			if redBag != nil {
				room.collectedRedBagMetrics = redBag.collectedRedBagMetrics
				if redBag.Type != nil {
					kind := float64(*redBag.Type)
					room.Type = &kind
				}
			}
		} else {
			room.LotteryID = activityID
			if lottery != nil {
				room.JoinTotal, room.PrizeCount, room.Average = lottery.JoinTotal, lottery.PrizeCount, lottery.Average
				room.LotteryName, room.PrizeType, room.StartTime = lottery.LotteryName, lottery.PrizeType, lottery.StartTime
				room.Conditions = lottery.Conditions
			}
		}
		rooms = append(rooms, room)
	}
	return rooms, rows.Err()
}
