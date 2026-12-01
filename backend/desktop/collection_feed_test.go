package main

import (
	"encoding/json"
	"fmt"
	"slices"
	"testing"
)

func TestCollectionFeedAcceptsArrayAndNumericKeyObject(t *testing.T) {
	const lotteryWeb = "111111111111"
	const lotteryRoom = "2111111111111111111"
	const redWeb = "333333333333"
	const redRoom = "4333333333333333333"

	room := func(web, room string, lottery, red bool) string {
		return fmt.Sprintf(`{"data":{"id_str":%q,"user_count":"12","owner":{"web_rid":%q},"others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":%t,"has_ongoing_lucky_money":%t}}}}`, room, web, lottery, red)
	}
	lottery := room(lotteryWeb, lotteryRoom, true, false)
	red := room(redWeb, redRoom, false, true)

	cases := []struct {
		name string
		data string
	}{
		{name: "array", data: `[` + lottery + `,` + red + `]`},
		{name: "numeric key object", data: `{"1":` + red + `,"0":` + lottery + `}`},
		{name: "nested numeric key object", data: `{"data":{"1":` + red + `,"0":` + lottery + `}}`},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			var reply collectionFeedResponse
			if err := json.Unmarshal([]byte(`{"status_code":0,"data":`+test.data+`}`), &reply); err != nil {
				t.Fatalf("unmarshal feed: %v", err)
			}
			rooms, marked := reply.rooms()
			if !marked {
				t.Fatal("activity marker was not detected")
			}
			if !slices.Equal(rooms.Lottery, []string{lotteryWeb}) {
				t.Fatalf("lottery rooms = %v", rooms.Lottery)
			}
			if !slices.Equal(rooms.RedBag, []string{redWeb}) {
				t.Fatalf("red bag rooms = %v", rooms.RedBag)
			}
			if entry, ok := rooms.entries[lotteryWeb]; !ok || entry.RoomID != lotteryRoom {
				t.Fatalf("lottery entry = %+v, exists=%v", entry, ok)
			}
			if entry, ok := rooms.entries[redWeb]; !ok || entry.RoomID != redRoom {
				t.Fatalf("red bag entry = %+v, exists=%v", entry, ok)
			}
		})
	}
}
