package main

import (
	"context"
	_ "embed"
	"encoding/json"
)

// These exact names and prices come from the ordered catalogue in 启航 2.0.6.
// The release uses the first listed price when a name appears more than once.
//
//go:embed red_bag_gift_prices.json
var redBagGiftPriceData string

var redBagGiftPrices = loadRedBagGiftPrices()

func loadRedBagGiftPrices() map[string]int64 {
	var prices map[string]int64
	if err := json.Unmarshal([]byte(redBagGiftPriceData), &prices); err != nil {
		panic("invalid bundled red packet gift price catalogue: " + err.Error())
	}
	return prices
}

func (s *server) backfillRedBagGiftPrices(ctx context.Context) error {
	_, err := s.db.Exec(ctx, `with recorded_prices as (
		select distinct on (a.user_id,a.window_id,a.activity_id)
			a.user_id,a.window_id,a.activity_id,price.value::bigint as unit
		from live_lottery_attempts a
		join local_history h on h.user_id=a.user_id and h.kind='winning'
			and h.legacy_details->>'source'='liveRedBag'
			and jsonb_typeof(h.legacy_details->'detail_key')='string'
			and md5(h.legacy_details->>'detail_key')=md5('live-red-bag:'||a.window_id||':'||a.activity_id)
			and (h.legacy_details->>'detail_key') collate "C"='live-red-bag:'||a.window_id||':'||a.activity_id
		join jsonb_each_text($1::jsonb) as price on price.key collate "C"=(h.legacy_details->>'prize_name')
		where a.task_type='redBag' and a.status='won' and a.prize_kind='gift' and a.gift_unit_diamond is null
		order by a.user_id,a.window_id,a.activity_id,h.id
	)
	update live_lottery_attempts a set gift_unit_diamond=p.unit
	from recorded_prices p
	where a.user_id=p.user_id and a.window_id=p.window_id and a.activity_id=p.activity_id and a.task_type='redBag'
		and a.gift_unit_diamond is null`, redBagGiftPriceData)
	return err
}
