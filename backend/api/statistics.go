package main

import (
	"context"
	"errors"
	"fmt"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
)

type historyMetric struct {
	Field string `json:"field"`
	Total string `json:"total"`
	Count int64  `json:"count"`
}

var dailyFields = []string{
	"lottery_participant_count", "lottery_win_count", "lottery_spend_diamond_count", "lottery_win_diamond_count",
	"red_bag_participant_count", "red_bag_win_count", "red_bag_spend_diamond_count", "red_bag_win_diamond_count",
	"physical_count",
}

func historyDateRange(query map[string]any) (*time.Time, *time.Time, error) {
	parse := func(key string) (*time.Time, error) {
		if query[key] == nil || query[key] == "" {
			return nil, nil
		}
		value, ok := query[key].(string)
		if !ok || len(value) != 10 {
			return nil, errors.New("日期须使用 YYYY-MM-DD 格式")
		}
		date, err := time.ParseInLocation(time.DateOnly, value, beijingZone)
		if err != nil || date.Year() < 1970 || date.Year() >= 9999 {
			return nil, errors.New("无效的历史筛选日期")
		}
		return &date, nil
	}
	start, err := parse("from")
	if err != nil {
		return nil, nil, err
	}
	end, err := parse("through")
	if err != nil {
		return nil, nil, err
	}
	if end != nil {
		if start != nil && end.Before(*start) {
			return nil, nil, errors.New("结束日期不能早于开始日期")
		}
		*end = end.AddDate(0, 0, 1)
	}
	return start, end, nil
}

type dailyQuerier interface {
	QueryRow(context.Context, string, ...any) pgx.Row
}

func dailyStatisticsSelectExprs() []string {
	expressions := make([]string, 0, 2*len(dailyFields))
	for _, field := range dailyFields {
		value := "legacy_details->>'" + field + "'"
		observed := dailyNumericObserved(field)
		expressions = append(
			expressions,
			"coalesce(trim_scale(sum(case when "+observed+" then ("+value+")::numeric end))::text,'0')",
			"count(*) filter (where "+observed+")",
		)
	}
	return expressions
}

func newDailyStatisticsScan() ([]historyMetric, []any) {
	statistics := make([]historyMetric, len(dailyFields))
	destinations := make([]any, 0, 2*len(dailyFields))
	for index, field := range dailyFields {
		statistics[index].Field = field
		destinations = append(destinations, &statistics[index].Total, &statistics[index].Count)
	}
	return statistics, destinations
}

func queryDailyStatistics(ctx context.Context, query dailyQuerier, filter string, arguments []any) ([]historyMetric, error) {
	statistics, destinations := newDailyStatisticsScan()
	err := query.QueryRow(ctx, "select "+strings.Join(dailyStatisticsSelectExprs(), ",")+" "+filter, arguments...).Scan(destinations...)
	return statistics, err
}

type giftBucket struct {
	Label   string `json:"label"`
	Records int64  `json:"records"`
	// Older desktops read Diamonds as an integer and use Recorded with it.
	Recorded          int64  `json:"recorded"`
	Diamonds          string `json:"diamonds"`
	KnownValueCount   int64  `json:"knownValueCount"`
	UnknownValueCount int64  `json:"unknownValueCount"`
	DiamondTotal      string `json:"diamondTotal"`
}

type giftStatistics struct {
	Summary giftBucket              `json:"summary"`
	Groups  map[string][]giftBucket `json:"groups"`
	Limit   int                     `json:"limit"`
}

func (s *server) giftStatistics(ctx context.Context, filter string, arguments []any) (*giftStatistics, error) {
	const limit = 20
	rows, err := s.db.Query(ctx, `with selected as (
		select id, occurred_at,
			to_char(coalesce(case when legacy_details->>'send_date' ~ '^[0-9]{12,14}$'
				then to_timestamp((legacy_details->>'send_date')::double precision / 1000) end,
				occurred_at) at time zone interval '+08:00','YYYY-MM-DD') as day,
			coalesce(nullif(legacy_details->>'room_id', ''), nullif(legacy_details->>'web_rid', ''),
				legacy_details->>'room_title', '') as room_key,
			nullif(legacy_details->>'room_title', '') as room_title,
			coalesce(legacy_details->>'gift_name', item) as gift_name,
			case when legacy_details->>'unit_diamond' ~ '^[0-9]{1,19}$'
				then (legacy_details->>'unit_diamond')::numeric end as integer_diamonds,
			case when jsonb_typeof(legacy_details->'unit_diamond') = 'number'
				or legacy_details->>'unit_diamond' ~ '^[0-9]{1,19}$'
				then (legacy_details->>'unit_diamond')::numeric end as diamonds
		`+filter+`
	), grouped as (
		select bucket.dimension, bucket.key,
			coalesce((array_agg(bucket.label order by occurred_at desc,id desc)
				filter (where bucket.label is not null))[1], nullif(bucket.key,''), '未记录') as label,
			count(*) as records,
			count(integer_diamonds) as recorded, coalesce(sum(integer_diamonds),0) as integer_diamonds,
			count(*) filter (where diamonds > 0) as known_value_count,
			count(*) filter (where diamonds <= 0) as unknown_value_count,
			coalesce(sum(diamonds),0) as diamonds, max(occurred_at) as last_sent_at
		from selected cross join lateral (values
			('summary', '', ''),
			('day', day, day),
			('room', room_key, room_title),
			('gift', gift_name, nullif(gift_name,''))
		) as bucket(dimension,key,label)
		group by bucket.dimension, bucket.key
	), ranked as (
		select *, row_number() over (partition by dimension order by
			case when dimension='day' then key end desc,
			case when dimension='room' then diamonds end desc, records desc,
			case when dimension='gift' then diamonds end desc,
			case when dimension='room' then last_sent_at end desc, key) as rank
		from grouped
	)
	select dimension,label,records,recorded,integer_diamonds::text,known_value_count,unknown_value_count,trim_scale(diamonds)::text
	from ranked where rank<=`+fmt.Sprintf("$%d", len(arguments)+1)+` order by dimension,rank`, append(arguments, limit)...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	result := &giftStatistics{Groups: make(map[string][]giftBucket), Limit: limit}
	for rows.Next() {
		var dimension string
		var bucket giftBucket
		if err := rows.Scan(&dimension, &bucket.Label, &bucket.Records, &bucket.Recorded, &bucket.Diamonds,
			&bucket.KnownValueCount, &bucket.UnknownValueCount, &bucket.DiamondTotal); err != nil {
			return nil, err
		}
		if dimension == "summary" {
			result.Summary = bucket
		} else {
			result.Groups[dimension] = append(result.Groups[dimension], bucket)
		}
	}
	return result, rows.Err()
}
