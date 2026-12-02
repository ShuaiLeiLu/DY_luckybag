package main

import (
	"encoding/json"
	"testing"
)

func TestParseLiveLotteryUpdate(t *testing.T) {
	if _, msg := parseLiveLotteryUpdate(map[string]any{"id": json.Number("0"), "status": "next"}); msg == "" {
		t.Fatal("expected error for invalid id")
	}
	if _, msg := parseLiveLotteryUpdate(map[string]any{"id": json.Number("7"), "status": "bogus"}); msg == "" {
		t.Fatal("expected error for invalid status")
	}
	if _, msg := parseLiveLotteryUpdate(map[string]any{"id": json.Number("7"), "status": liveLotteryAccountMuted, "mutedDays": json.Number("0")}); msg == "" {
		t.Fatal("expected error for zero mutedDays")
	}
	if _, msg := parseLiveLotteryUpdate(map[string]any{"id": json.Number("7"), "status": liveLotteryBrowserStartError, "browserStartFailureCount": json.Number("1")}); msg == "" {
		t.Fatal("expected error for empty message on browser start error")
	}
	if _, msg := parseLiveLotteryUpdate(map[string]any{
		"id":     json.Number("7"),
		"status": "lost",
		"prize":  map[string]any{"kind": "diamond", "quantity": json.Number("10")},
	}); msg == "" {
		t.Fatal("prize must be rejected when status != won")
	}
	if _, msg := parseLiveLotteryUpdate(map[string]any{
		"id":               json.Number("7"),
		"status":           "joined",
		"joinedObservedAt": json.Number("1700000000000"),
	}); msg == "" {
		t.Fatal("joinedObservedAt must require retryReceipt=true")
	}
	req, msg := parseLiveLotteryUpdate(map[string]any{
		"id":               json.Number("7"),
		"status":           "joined",
		"activityId":       "999",
		"retryReceipt":     true,
		"joinedObservedAt": json.Number("1700000000000"),
	})
	if msg != "" || req.id != 7 || req.activity != "999" || len(req.receiptHash) == 0 || req.observedJoin.IsZero() {
		t.Fatalf("unexpected parsed retryReceipt update: req=%+v msg=%q", req, msg)
	}
}
