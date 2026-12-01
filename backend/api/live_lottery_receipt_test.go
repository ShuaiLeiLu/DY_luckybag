package main

import (
	"crypto/sha256"
	"encoding/hex"
	"testing"
)

func TestLiveReceiptSource(t *testing.T) {
	for _, test := range []struct {
		name   string
		input  map[string]any
		status string
		source string
		valid  bool
	}{
		{name: "non receipt status", status: "assigned", valid: true},
		{name: "legacy dom default", status: "joined", valid: true, source: "dom"},
		{name: "explicit dom", input: map[string]any{"receiptSource": "dom"}, status: "lost", valid: true, source: "dom"},
		{name: "platform", input: map[string]any{"receiptSource": "platform"}, status: "won", valid: true, source: "platform"},
		{name: "unknown source", input: map[string]any{"receiptSource": "local"}, status: "joined"},
		{name: "non string source", input: map[string]any{"receiptSource": true}, status: "unconfirmed"},
	} {
		t.Run(test.name, func(t *testing.T) {
			source, valid := liveReceiptSource(test.input, test.status)
			if source != test.source || valid != test.valid {
				t.Fatalf("liveReceiptSource() = %q, %t; want %q, %t", source, valid, test.source, test.valid)
			}
		})
	}
}

func TestLivePlatformReceiptHash(t *testing.T) {
	digest := sha256.Sum256([]byte(`{"status_code":0}`))
	validHash := hex.EncodeToString(digest[:])
	for _, test := range []struct {
		name   string
		input  map[string]any
		status string
		source string
		valid  bool
	}{
		{name: "non receipt status", status: "assigned", valid: true},
		{name: "dom without hash", input: map[string]any{"receiptSource": "dom"}, status: "lost", source: "dom", valid: true},
		{name: "platform requires hash", input: map[string]any{"receiptSource": "platform"}, status: "joined", source: "platform"},
		{name: "valid platform hash", input: map[string]any{"receiptSource": "platform", "platformReceiptHash": validHash}, status: "won", source: "platform", valid: true},
		{name: "short hash", input: map[string]any{"receiptSource": "platform", "platformReceiptHash": "abcd"}, status: "lost", source: "platform"},
		{name: "non hex hash", input: map[string]any{"receiptSource": "platform", "platformReceiptHash": "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"}, status: "lost", source: "platform"},
		{name: "dom with platform hash", input: map[string]any{"receiptSource": "dom", "platformReceiptHash": validHash}, status: "joined", source: "dom"},
		{name: "non string hash", input: map[string]any{"receiptSource": "platform", "platformReceiptHash": true}, status: "joined", source: "platform"},
	} {
		t.Run(test.name, func(t *testing.T) {
			hash, valid := livePlatformReceiptHash(test.input, test.status, test.source)
			if valid != test.valid {
				t.Fatalf("livePlatformReceiptHash() valid = %t; want %t", valid, test.valid)
			}
			if valid && test.valid && len(hash) != 0 && len(hash) != sha256.Size {
				t.Fatalf("livePlatformReceiptHash() length = %d", len(hash))
			}
		})
	}
}
