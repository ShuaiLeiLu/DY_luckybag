package main

import (
	"context"
	"fmt"
)

type winningBucket struct {
	Label    string `json:"label"`
	Records  int64  `json:"records"`
	Recorded int64  `json:"recorded"`
	Quantity string `json:"quantity"`
}

type winningStatistics struct {
	Summary winningBucket              `json:"summary"`
	Groups  map[string][]winningBucket `json:"groups"`
	Limit   int                        `json:"limit"`
}

func (s *server) winningStatistics(ctx context.Context, filter string, arguments []any) (*winningStatistics, error) {
	const limit = 20
	rows, err := s.db.Query(ctx, `with selected as (
		select to_char(occurred_at at time zone interval '+08:00','YYYY-MM-DD') as day,
			case when legacy_details is null then nullif(btrim(item),'')
				when legacy_details->>'source'='liveLottery' then coalesce(nullif(btrim(legacy_details->>'prize_name'),''),'奖品未记录')
				else nullif(btrim(legacy_details->>'prize_name'),'') end as prize,
			nullif(btrim(legacy_details->>'task_type'),'') as task_type,
			case when legacy_details is null or legacy_details->>'prize_count' is not null then quantity end as prize_quantity
		`+filter+`
	), grouped as (
		select bucket.dimension, bucket.label, count(*) as records,
			count(prize_quantity) as recorded, coalesce(sum(prize_quantity),0) as quantity
		from selected cross join lateral (values
			('summary',''), ('day',day), ('prize',prize), ('task',task_type)
		) as bucket(dimension,label)
		group by bucket.dimension,bucket.label
	), ranked as (
		select *, row_number() over (partition by dimension order by
			case when dimension='day' then label end desc nulls last, records desc, label nulls last) as rank
		from grouped
	)
	select dimension,coalesce(label,'未记录（旧库字段缺失）'),records,recorded,quantity::text
	from ranked where rank<=`+fmt.Sprintf("$%d", len(arguments)+1)+` order by dimension,rank`, append(arguments, limit)...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	result := &winningStatistics{Groups: make(map[string][]winningBucket), Limit: limit}
	for rows.Next() {
		var dimension string
		var bucket winningBucket
		if err := rows.Scan(&dimension, &bucket.Label, &bucket.Records, &bucket.Recorded, &bucket.Quantity); err != nil {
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
