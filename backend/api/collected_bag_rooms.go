package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"net/http"
	"strconv"
	"strings"
	"time"
)

const minimumCollectRemainingSeconds = 60

type collectedBagRoom struct {
	Kind        string                   `json:"kind"`
	ActivityID  string                   `json:"activity_id"`
	WebRID      string                   `json:"web_rid"`
	EndTime     int64                    `json:"end_time"`
	RoomID      *string                  `json:"room_id,omitempty"`
	OnlineTotal *int64                   `json:"online_total,omitempty"`
	LuckyCount  *int64                   `json:"lucky_count,omitempty"`
	LotteryType *float64                 `json:"lottery_type,omitempty"`
	HitRate     *float64                 `json:"hit_rate,omitempty"`
	Lottery     *collectedLotteryDetails `json:"lottery_metrics,omitempty"`
	RedBag      *collectedRedBagDetails  `json:"red_bag,omitempty"`
}

type collectedLotteryDetails struct {
	JoinTotal   *int64 `json:"joinTotal,omitempty"`
	PrizeCount  *int64 `json:"prizeCount,omitempty"`
	Average     *int64 `json:"average,omitempty"`
	LotteryName string `json:"lotteryName,omitempty"`
	PrizeType   *int64 `json:"lotteryType,omitempty"`
	StartTime   *int64 `json:"startTime,omitempty"`
	Conditions  string `json:"conditions,omitempty"`
}

type collectedBagRoomIDs struct {
	Lottery []string `json:"lotteryWebRidList"`
	RedBag  []string `json:"redBagWebRidList"`
}

func collectedRoomID(value any) (string, bool) {
	var id string
	switch source := value.(type) {
	case string:
		id = source
	case json.Number:
		id = source.String()
		if id == "0" || strings.ContainsAny(id, "-.eE+") {
			return "", false
		}
	}
	return id, strings.TrimSpace(id) != "" && historyText(id, 120)
}

func collectedNonnegativeNumber(value any) (float64, bool) {
	number, ok := value.(json.Number)
	if !ok {
		return 0, false
	}
	result, err := number.Float64()
	return result, err == nil && result >= 0 && !math.IsInf(result, 0)
}

func readCollectedBagRooms(input map[string]any, minimumEnd int64) ([]collectedBagRoom, error) {
	rooms := make([]collectedBagRoom, 0)
	for _, list := range []struct{ name, kind, activityField string }{
		{"lotteryList", "lottery", "lotteryId"},
		{"redBagList", "redBag", "redBagId"},
	} {
		if input[list.name] == nil {
			continue
		}
		items, ok := input[list.name].([]any)
		if !ok {
			return nil, errors.New(list.name + " 必须是数组")
		}
		seen := make(map[string]bool, len(items))
		for _, item := range items {
			fields, _ := item.(map[string]any)
			activityID, validActivity := collectedRoomID(fields[list.activityField])
			webRID, validRoom := collectedRoomID(fields["webRid"])
			endTime, validEnd := readID(fields["endTime"])
			if !validActivity || !validRoom || !validEnd {
				return nil, errors.New(list.name + " 中的记录需要活动 ID、房间 ID 和秒级结束时间")
			}
			if seen[activityID] {
				continue
			}
			seen[activityID] = true
			if endTime >= minimumEnd {
				room := collectedBagRoom{
					Kind: list.kind, ActivityID: activityID, WebRID: webRID, EndTime: endTime,
				}
				if err := room.readDetails(fields); err != nil {
					return nil, err
				}
				rooms = append(rooms, room)
			}
		}
	}
	return rooms, nil
}

func (room *collectedBagRoom) readDetails(fields map[string]any) error {
	if value := fields["roomId"]; value != nil {
		id, ok := collectedRoomID(value)
		if !ok {
			return errors.New("roomId 必须是房间 ID")
		}
		room.RoomID = &id
	}
	if value := fields["onlineTotal"]; value != nil {
		count, ok := collectedNonnegativeCount(value)
		if !ok {
			return errors.New("onlineTotal 必须是非负整数")
		}
		room.OnlineTotal = &count
	}
	if room.Kind == "redBag" {
		details, err := readCollectedRedBagDetails(fields)
		room.RedBag = details
		return err
	}
	if value := fields["luckyCount"]; value != nil {
		count, ok := collectedNonnegativeCount(value)
		if !ok {
			return errors.New("luckyCount 必须是非负整数")
		}
		room.LuckyCount = &count
	}
	if value := fields["type"]; value != nil {
		kind := bagJSONNumber(value)
		if math.IsNaN(kind) || math.IsInf(kind, 0) {
			return errors.New("type 必须是有效的福袋类型")
		}
		room.LotteryType = &kind
	}
	if value := fields["hitRate"]; value != nil {
		rate, ok := collectedNonnegativeNumber(value)
		if !ok {
			return errors.New("hitRate 必须是非负数")
		}
		room.HitRate = &rate
	}
	var details collectedLotteryDetails
	if conditions, ok := fields["conditions"].(string); ok && !strings.ContainsRune(conditions, 0) {
		details.Conditions = conditions
	}
	if value := fields["lotteryName"]; value != nil {
		name, ok := value.(string)
		if !ok || !historyText(name, 160) {
			return errors.New("lotteryName 必须是有效的奖品名称")
		}
		details.LotteryName = name
	}
	for _, field := range []struct {
		name        string
		destination **int64
	}{
		{"joinTotal", &details.JoinTotal}, {"prizeCount", &details.PrizeCount}, {"average", &details.Average},
		{"lotteryType", &details.PrizeType}, {"startTime", &details.StartTime},
	} {
		if value := fields[field.name]; value != nil {
			count, ok := collectedNonnegativeCount(value)
			if !ok {
				return errors.New(field.name + " 必须是非负整数")
			}
			*field.destination = &count
		}
	}
	if details != (collectedLotteryDetails{}) {
		room.Lottery = &details
	}
	return nil
}

func collectedNonnegativeCount(value any) (int64, bool) {
	count, err := strconv.ParseInt(fmt.Sprint(value), 10, 64)
	return count, err == nil && count >= 0
}

func (s *server) addCollectedBagRooms(w http.ResponseWriter, r *http.Request) {
	now := time.Now().Unix()
	rooms, err := readCollectedBagRooms(body(r), now+minimumCollectRemainingSeconds)
	if err != nil {
		write(w, response{Code: 400, Message: err.Error()})
		return
	}
	ctx := r.Context()
	userID := currentUser(r).UserID
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	if _, err := tx.Exec(ctx, "delete from collected_bag_rooms where user_id=$1 and end_time<=$2", userID, now); err != nil {
		serverError(w, err)
		return
	}
	if _, err := tx.Exec(ctx, `insert into collected_bag_rooms as c(user_id,kind,activity_id,web_rid,end_time,
			room_id,online_total,lucky_count,lottery_type,hit_rate,lottery_metrics,red_bag)
		select $1,room.kind,room.activity_id,room.web_rid,room.end_time,room.room_id,room.online_total,room.lucky_count,
			room.lottery_type,room.hit_rate,room.lottery_metrics,room.red_bag
		from jsonb_to_recordset($2::jsonb) as room(kind text, activity_id text, web_rid text, end_time bigint,
			room_id text, online_total bigint, lucky_count bigint, lottery_type double precision, hit_rate double precision,
			lottery_metrics jsonb, red_bag jsonb)
		order by room.kind,room.activity_id
		on conflict (user_id,kind,activity_id) do update set
			room_id=coalesce(c.room_id,excluded.room_id),
			online_total=coalesce(c.online_total,excluded.online_total),
			lucky_count=coalesce(c.lucky_count,excluded.lucky_count),
			lottery_type=coalesce(c.lottery_type,excluded.lottery_type),
			hit_rate=coalesce(c.hit_rate,excluded.hit_rate),
			lottery_metrics=case
				when c.lottery_metrics is null then excluded.lottery_metrics
				when excluded.lottery_metrics is null then c.lottery_metrics
				else excluded.lottery_metrics || c.lottery_metrics
			end,
			red_bag=case
				when c.red_bag is null then excluded.red_bag
				when excluded.red_bag is null then c.red_bag
				else excluded.red_bag || c.red_bag
			end
		where c.web_rid=excluded.web_rid and c.end_time=excluded.end_time
		and (c.room_id is null or excluded.room_id is null or c.room_id=excluded.room_id)
		and (c.lottery_type is null or excluded.lottery_type is null or c.lottery_type=excluded.lottery_type)
		and (
			c.red_bag->>'type' is null or excluded.red_bag->>'type' is null or c.red_bag->>'type'=excluded.red_bag->>'type'
		) and (
			(c.room_id is null and excluded.room_id is not null) or
			(c.online_total is null and excluded.online_total is not null) or
			(c.lucky_count is null and excluded.lucky_count is not null) or
			(c.lottery_type is null and excluded.lottery_type is not null) or
			(c.hit_rate is null and excluded.hit_rate is not null) or
			(excluded.lottery_metrics is not null and not coalesce(c.lottery_metrics @> excluded.lottery_metrics, false)) or
			(excluded.red_bag is not null and not coalesce(c.red_bag @> excluded.red_bag, false)))`, userID, rooms); err != nil {
		serverError(w, err)
		return
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200})
}

func readCollectedRoomIDs(input any) ([]string, bool) {
	if input == nil {
		return nil, true
	}
	items, ok := input.([]any)
	if !ok {
		return nil, false
	}
	ids := make([]string, 0, len(items))
	seen := make(map[string]bool, len(items))
	for _, item := range items {
		id, valid := collectedRoomID(item)
		if !valid {
			return nil, false
		}
		if !seen[id] {
			ids = append(ids, id)
			seen[id] = true
		}
	}
	return ids, true
}

func (s *server) checkCollectedBagRooms(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	lottery, lotteryOK := readCollectedRoomIDs(input["lotteryWebRidList"])
	redBag, redBagOK := readCollectedRoomIDs(input["redBagWebRidList"])
	if !lotteryOK || !redBagOK {
		write(w, response{Code: 400, Message: "房间列表必须是有效的房间 ID 数组"})
		return
	}
	requireExecutionDetails := input["requireExecutionDetails"] == true
	rows, err := s.db.Query(r.Context(), `with requested as (
		select 'lottery' as kind, web_rid, position from unnest($2::text[]) with ordinality as x(web_rid,position)
		union all
		select 'redBag' as kind, web_rid, position from unnest($3::text[]) with ordinality as x(web_rid,position)
	)
	select r.kind,r.web_rid from requested r where not exists (
		select 1 from collected_bag_rooms c
		where c.user_id=$1 and c.kind=r.kind and c.web_rid=r.web_rid and c.end_time>$4
		and (not $5 or (c.room_id is not null and (
			(c.kind='lottery' and c.lottery_type is not null) or
			(c.kind='redBag' and c.red_bag->>'type' in ('1','2') and nullif(c.red_bag->>'redBagSubType','') is not null)
		)))
	) order by r.kind,r.position`, currentUser(r).UserID, lottery, redBag, time.Now().Unix(), requireExecutionDetails)
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	needed := collectedBagRoomIDs{Lottery: []string{}, RedBag: []string{}}
	for rows.Next() {
		var kind, id string
		if err := rows.Scan(&kind, &id); err != nil {
			serverError(w, err)
			return
		}
		if kind == "lottery" {
			needed.Lottery = append(needed.Lottery, id)
		} else {
			needed.RedBag = append(needed.RedBag, id)
		}
	}
	if err := rows.Err(); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: needed})
}
