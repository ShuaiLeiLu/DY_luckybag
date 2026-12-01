package main

import (
	"context"
	"errors"
	"math/rand/v2"
	"net/http"
	"time"
)

type collectedMatchCriteria struct {
	kind                 string
	minRemaining         float64
	maxRemaining         float64
	maxOnline            *float64
	minLucky             *float64
	minHitRate           *float64
	fansClubRequired     *bool
	roomLimit            int64
	random               bool
	allowAdjustment      bool
	smartSelectJoinCount bool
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
const collectedMatchAmbiguous = "多个候选符合条件，房间排序规则待验证"
const collectedMatchAdjustment = "暂无严格匹配，调剂规则待验证"
const collectedMatchNoCandidate = "暂无符合条件的直播间"
const collectedMatchSmartPending = "暂无严格匹配候选，智能进房人数规则待验证"

type collectedMatchResult struct {
	RequestID string              `json:"requestId"`
	Status    string              `json:"status"`
	Room      *collectedMatchRoom `json:"room,omitempty"`
	Message   string              `json:"message,omitempty"`
}

func collectedMatchFilters(request map[string]any) (collectedMatchCriteria, bool) {
	kind, _ := request["taskType"].(string)
	criteria := collectedMatchCriteria{kind: kind, minRemaining: 40, maxRemaining: 600, roomLimit: 1}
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
	if kind == "redBag" {
		criteria.maxRemaining = 300
	}
	order, validOrder := request["order"].(map[string]any)
	if request["order"] != nil && !validOrder {
		return criteria, false
	}
	preferThousand := false
	for name, value := range order {
		switch name {
		case "mode":
			if value != "random" && value != "totalValue" {
				return criteria, false
			}
		case "preferThousand":
			var ok bool
			preferThousand, ok = value.(bool)
			if !ok {
				return criteria, false
			}
		default:
			return criteria, false
		}
	}
	criteria.random = order["mode"] == "random" && !preferThousand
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
			limit, ok := collectedNonnegativeNumber(value)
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
	return criteria, criteria.minRemaining <= criteria.maxRemaining && (kind != "redBag" || criteria.redBag.valid())
}

func (criteria collectedMatchCriteria) includesLottery(room *collectedMatchRoom) (eligible, known bool) {
	if (criteria.maxOnline != nil && room.OnlineTotal != nil && float64(*room.OnlineTotal) > *criteria.maxOnline) ||
		(criteria.minLucky != nil && room.LuckyCount != nil && float64(*room.LuckyCount) < *criteria.minLucky) ||
		(criteria.minHitRate != nil && room.HitRate != nil && *room.HitRate < *criteria.minHitRate) ||
		(criteria.fansClubRequired != nil && room.Type != nil && (*room.Type == fansClubLotteryType) != *criteria.fansClubRequired) {
		return false, true
	}
	return true, (criteria.maxOnline == nil || room.OnlineTotal != nil) &&
		(criteria.minLucky == nil || room.LuckyCount != nil) && (criteria.minHitRate == nil || room.HitRate != nil) &&
		(criteria.fansClubRequired == nil || room.Type != nil)
}

func (criteria collectedMatchCriteria) selectRoom(rooms []collectedMatchRoom, now int64) (*collectedMatchRoom, string) {
	var selected *collectedMatchRoom
	var candidates []*collectedMatchRoom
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
		if criteria.random {
			candidates = append(candidates, room)
			continue
		}
		if selected != nil {
			return nil, collectedMatchAmbiguous
		}
		selected = room
	}
	if uncertain {
		return nil, collectedMatchMissingDetails
	}
	if len(candidates) > 0 {
		return candidates[rand.IntN(len(candidates))], ""
	}
	if selected == nil && criteria.allowAdjustment {
		return nil, collectedMatchAdjustment
	}
	return selected, ""
}

func (criteria collectedMatchCriteria) matchResult(rooms []collectedMatchRoom, now int64) collectedMatchResult {
	result := collectedMatchResult{Status: "ERROR"}
	room, reason := criteria.selectRoom(rooms, now)
	switch {
	case reason == collectedMatchMissingDetails || reason == collectedMatchAdjustment:
		result.Status, result.Message = "NO_MATCH", reason
	case reason == collectedMatchAmbiguous:
		result.Status, result.Message = "NO_MATCH", "多个候选符合条件，正在等待候选变化"
	case reason != "":
		result.Message = reason
	case room == nil:
		result.Status, result.Message = "NO_MATCH", collectedMatchNoCandidate
		if criteria.smartSelectJoinCount {
			result.Message = collectedMatchSmartPending
		}
	default:
		result.Status, result.Room = "STRICT_MATCH", room
	}
	return result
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
	// Keep strict matches in place before assigning capacity to requests that allow a random choice.
	for _, random := range []bool{false, true} {
		for i := range results {
			result := &results[i]
			if result.Status != "" || criteria[i].random != random {
				continue
			}
			limit := criteria[i].roomLimit
			if batchLimit > 0 {
				limit = min(limit, batchLimit)
			}
			available := rooms
			if random && len(usage) > 0 {
				available = make([]collectedMatchRoom, 0, len(rooms))
				for _, candidate := range rooms {
					use := usage[candidate.WebRID]
					if use.count < limit && (use.limit == 0 || use.count < use.limit) {
						available = append(available, candidate)
					}
				}
			}
			matched := criteria[i].matchResult(available, now)
			matched.RequestID = result.RequestID
			*result = matched
			if result.Room != nil {
				use := usage[result.Room.WebRID]
				if use.limit > 0 {
					limit = min(limit, use.limit)
				}
				usage[result.Room.WebRID] = roomUse{count: use.count + 1, limit: limit}
			}
		}
	}
	for i := range results {
		result := &results[i]
		if result.Room != nil {
			use := usage[result.Room.WebRID]
			if use.count > use.limit {
				result.Status, result.Room, result.Message = "ERROR", nil, "同房间候选超过本批名额，分配顺序待验证"
			}
		}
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
