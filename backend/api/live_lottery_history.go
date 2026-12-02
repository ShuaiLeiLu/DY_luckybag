package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
)

type liveLotteryPrize struct {
	Kind     string `json:"kind"`
	Name     string `json:"name,omitempty"`
	Quantity int64  `json:"quantity"`
	GiftUnit *int64 `json:"-"`
}

func readLiveLotteryPrize(value any) (*liveLotteryPrize, bool) {
	if value == nil {
		return nil, true
	}
	fields, ok := value.(map[string]any)
	if !ok {
		return nil, false
	}
	number, ok := fields["quantity"].(json.Number)
	quantity, err := number.Int64()
	if !ok || err != nil || quantity < 0 || quantity > 1_000_000_000 {
		return nil, false
	}
	kind, _ := fields["kind"].(string)
	switch kind {
	case "diamond":
		return &liveLotteryPrize{Kind: kind, Name: "钻石", Quantity: quantity}, true
	case "item", "gift":
		name, _ := fields["name"].(string)
		name = strings.TrimSpace(name)
		if quantity > 0 && name != "" && historyText(name, 160) {
			prize := &liveLotteryPrize{Kind: kind, Name: name, Quantity: quantity}
			if kind == "gift" {
				if price, ok := redBagGiftPrices[name]; ok {
					prize.GiftUnit = &price
				}
			}
			return prize, true
		}
	}
	return nil, false
}

func (prize liveLotteryPrize) validForTask(kind string) bool {
	return prize.Kind == "diamond" || (prize.Kind == "gift" && kind == "redBag") ||
		(prize.Kind == "item" && kind == "lottery")
}

func recordLiveLotteryWin(ctx context.Context, tx pgx.Tx, owner int64, task *liveLotteryTask, now time.Time, prize *liveLotteryPrize, receiptSource string) (*feishuWinNotification, error) {
	if task.ActivityID == nil || task.WebRID == nil {
		return nil, errors.New("winning lottery task is missing its registered activity")
	}
	if _, err := tx.Exec(ctx, `select id from users where id=$1 for no key update`, owner); err != nil {
		return nil, err
	}
	var window, group string
	actualKind := task.currentActivityKind()
	err := tx.QueryRow(ctx, `select coalesce(window_name,''),coalesce(group_name,'') from live_lottery_attempts
		where user_id=$1 and task_id=$2 and activity_id=$3 and task_type=$4`, owner, task.ID, *task.ActivityID, actualKind).Scan(&window, &group)
	if err != nil && !errors.Is(err, pgx.ErrNoRows) {
		return nil, err
	}
	notice := &feishuWinNotification{kind: actualKind, windowID: task.WindowID, windowName: window, prize: prize}
	if actualKind == "lottery" && receiptSource == "platform" && prize == nil {
		// The original query handler announces an unknown award without writing a prize detail.
		return notice, nil
	}
	record := historyRecord{Kind: "winning", OccurredAt: now.Truncate(time.Microsecond), Group: group, Item: "福袋中奖"}
	source, keyPrefix := liveLotteryMode, "live-lottery"
	if actualKind == "redBag" {
		record.Item = "红包中奖"
		source, keyPrefix = liveRedBagMode, "live-red-bag"
	}
	detail := map[string]any{
		"source": source, "task_type": actualKind, "task_id": task.ID, "window_id": task.WindowID,
		"detail_key":  fmt.Sprintf("%s:%d:%s", keyPrefix, task.WindowID, *task.ActivityID),
		"activity_id": *task.ActivityID, "web_rid": *task.WebRID, "room_id": task.RoomID, "win_time": now.UnixMilli(),
	}
	if window != "" {
		detail["window_name"] = window
	}
	if group != "" {
		detail["group_name"] = group
	}
	if prize != nil {
		record.Item, record.Quantity = prize.Name, prize.Quantity
		detail["prize_name"], detail["prize_count"] = prize.Name, prize.Quantity
		detail["prize_kind"] = prize.Kind
		if prize.GiftUnit != nil {
			detail["gift_unit_diamond"] = *prize.GiftUnit
			detail["diamond_equivalent"] = prize.Quantity * *prize.GiftUnit
		}
	} else if actualKind == "lottery" {
		// Match the original history detail without counting an unconfirmed physical prize.
		record.Item, record.Quantity = "未知物品", 1
		detail["prize_name"], detail["prize_count"] = record.Item, record.Quantity
	}
	record.LegacyDetails, err = json.Marshal(detail)
	if err != nil {
		return nil, err
	}
	inserted, err := insertHistoryRecord(ctx, tx, owner, record)
	if err != nil || inserted == 0 {
		return nil, err
	}
	return notice, nil
}
