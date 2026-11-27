package main

import (
	"fmt"
	"testing"
)

func TestLotterySecondInspectReadsSeparatedCounts(t *testing.T) {
	minimum := 0.2
	for _, body := range []string{
		"00:20\n100人已参加\n10个福袋",
		"00:20\n100\u00a0人已参加\n10\u3000个福袋",
		"00:20\n100\n人已参加\n10\n个福袋",
	} {
		stats := readLotteryPanelStats(body)
		if stats.Participants == nil || *stats.Participants != 100 || stats.BagCount == nil || *stats.BagCount != 10 ||
			!belowLotterySecondInspectMinimum(stats, &minimum) {
			t.Fatalf("did not reject 10 bags for 100 participants in %q", body)
		}
	}
}

func TestBrowserLotteryDrawTime(t *testing.T) {
	const id = "9400111122223333"
	const seconds = 1795614519
	tests := []struct {
		name, input string
		valid       bool
	}{
		{"JSON number", "1795614519", true},
		{"decimal string", `"1795614519"`, true},
		{"invalid string", `"1795614519wrong"`, false},
		{"fractional seconds", "1795614519.5", false},
		{"zero", `"0"`, false},
		{"null", "null", false},
		{"overflow", `"9223372036854775808"`, false},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			info := decodeBrowserLottery([]byte(fmt.Sprintf(`{"lottery_id_str":%q,"draw_time":%s}`, id, tt.input)))
			if !tt.valid {
				if info != nil {
					t.Fatalf("accepted invalid draw time %s", tt.input)
				}
				return
			}
			if info == nil || info.DrawTime != seconds || info.ID != id {
				t.Fatalf("invalid lottery record: %+v", info)
			}
		})
	}
}

func TestBrowserLotteryActivityID(t *testing.T) {
	for _, sample := range []struct {
		name, raw, want string
	}{
		{"original numeric field", "8400111122223333", "8400111122223333"},
		{"large integer without rounding", "9400111122223333", "9400111122223333"},
		{"same ID as a string", `"9400111122223333"`, "9400111122223333"},
		{"string keeps leading zeroes", `"009400111122223333"`, "009400111122223333"},
		{"missing field", "", ""},
		{"null", "null", ""},
		{"empty", `""`, ""},
		{"surrounding whitespace", `" 8400111122223333"`, ""},
		{"scientific notation", "8.400111122223333e15", ""},
		{"fractional number", "8400111122223333.5", ""},
		{"negative number", "-8400111122223333", ""},
		{"zero number", "0", ""},
		{"boolean", "true", ""},
	} {
		t.Run(sample.name, func(t *testing.T) {
			fields := `"draw_time":1795614519,"lottery_id":8400111122223333`
			if sample.raw != "" {
				fields += `,"lottery_id_str":` + sample.raw
			}
			got := decodeBrowserLottery([]byte("{" + fields + "}"))
			if sample.want == "" {
				if got != nil {
					t.Fatalf("accepted invalid identifier as %q", got.ID)
				}
				return
			}
			if got == nil || got.ID != sample.want {
				t.Fatalf("decoded identifier %+v, want %q", got, sample.want)
			}
		})
	}
}
