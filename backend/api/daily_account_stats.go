package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"strings"

	"github.com/jackc/pgx/v5"
)

type dailyOverview struct {
	AccountCount            int64  `json:"accountCount"`
	WalletDiamonds          string `json:"walletDiamonds"`
	LotteryParticipations   int64  `json:"lotteryParticipations"`
	LotteryWins             int64  `json:"lotteryWins"`
	LotteryEarned           string `json:"lotteryEarned"`
	LotterySpent            string `json:"lotterySpent"`
	RedpacketParticipations int64  `json:"redpacketParticipations"`
	RedpacketWins           int64  `json:"redpacketWins"`
	RedpacketEarned         string `json:"redpacketEarned"`
	RedpacketSpent          string `json:"redpacketSpent"`
}

type winningOverview struct {
	TotalDiamonds string `json:"totalDiamonds"`
	LotteryCount  int64  `json:"lotteryCount"`
	RedBagCount   int64  `json:"redBagCount"`
	PhysicalCount int64  `json:"physicalCount"`
}

var dailySortExpressions = map[string]string{
	"lottery_participation_count":   "lottery_joins",
	"lottery_win_count":             "lottery_wins",
	"lottery_win_rate":              "case when lottery_joins>0 then lottery_wins::numeric/lottery_joins else 0 end",
	"lottery_earned_diamonds":       "lottery_earned",
	"lottery_spent_diamonds":        "lottery_spent",
	"redpacket_participation_count": "red_joins",
	"redpacket_win_count":           "red_wins",
	"redpacket_win_rate":            "case when red_joins>0 then red_wins::numeric/red_joins else 0 end",
	"redpacket_earned_diamonds":     "red_earned",
	"redpacket_spent_diamonds":      "red_spent",
	"daily_total_earned_diamonds":   "(lottery_earned + red_earned)",
	"wallet_diamonds":               "wallet_diamonds",
}

func readHistoryPageSize(query map[string]any) (int64, error) {
	if query["pageSize"] == nil {
		return historyPageSize, nil
	}
	size, ok := readID(query["pageSize"])
	if !ok || (size != 10 && size != 20 && size != 25 && size != 50 && size != 100) {
		return 0, errors.New("无效的每页条数")
	}
	return size, nil
}

func dailyNumericExpr(field string) string {
	val := "legacy_details->>'" + field + "'"
	return "coalesce(case when " + val + " ~ '^[0-9]+(\\.[0-9]+)?$' then (" + val + ")::numeric end,0)"
}

func dailyOrderClause(query map[string]any, accountGranularity bool) string {
	sortField, _ := query["sortField"].(string)
	sortOrder, _ := query["sortOrder"].(string)
	expr, ok := dailySortExpressions[strings.TrimSpace(sortField)]
	if ok {
		dir := "desc"
		if strings.EqualFold(strings.TrimSpace(sortOrder), "ascend") || strings.EqualFold(strings.TrimSpace(sortOrder), "asc") {
			dir = "asc"
		}
		if accountGranularity {
			return expr + " " + dir + " nulls last, last_active_date desc, group_name, window_name"
		}
		return expr + " " + dir + " nulls last, occurred_at desc, id desc, group_name, window_name"
	}
	if accountGranularity {
		return "last_active_date desc, (lottery_earned + red_earned) desc, group_name, window_name"
	}
	return "occurred_at desc, id desc, group_name, window_name"
}

func queryDailyOverviewAndRows(
	ctx context.Context,
	db historyQuerier,
	userID int64,
	filter string,
	arguments []any,
	query map[string]any,
	page, pageSize int64,
) (*dailyOverview, []historyRecord, int64, int64, error) {
	granularity, _ := query["granularity"].(string)
	byAccount := strings.TrimSpace(granularity) == "account"
	baseCTE := `with window_meta as (
		select w.id::text as win_id, w.name as win_name, g.name as grp_name,
			row_number() over (order by g.id, w.id) as win_seq,
			coalesce(w.wallet_diamonds,0)::numeric as wallet_diamonds
		from browser_windows w
		join browser_groups g on g.user_id=w.user_id and g.id=w.group_id
		where w.user_id=$1
	), filtered as (
		select id, occurred_at, group_name, item, quantity, legacy_details,
			coalesce(nullif(legacy_details->>'window_id',''), coalesce(legacy_details->>'window_name','') || '@' || group_name) as account_key,
			coalesce(legacy_details->>'window_id','') as window_id_text,
			coalesce(legacy_details->>'window_name','') as window_name,
			coalesce(nullif(legacy_details->>'date',''), to_char(occurred_at at time zone interval '+08:00','YYYY-MM-DD')) as stat_date,
			` + dailyNumericExpr("lottery_participant_count") + `::bigint as lottery_joins,
			` + dailyNumericExpr("lottery_win_count") + `::bigint as lottery_wins,
			` + dailyNumericExpr("lottery_win_diamond_count") + ` as lottery_earned,
			` + dailyNumericExpr("lottery_spend_diamond_count") + ` as lottery_spent,
			` + dailyNumericExpr("red_bag_participant_count") + `::bigint as red_joins,
			` + dailyNumericExpr("red_bag_win_count") + `::bigint as red_wins,
			` + dailyNumericExpr("red_bag_win_diamond_count") + ` as red_earned,
			` + dailyNumericExpr("red_bag_spend_diamond_count") + ` as red_spent,
			` + dailyNumericExpr("physical_count") + `::bigint as physical_count
		` + filter + `
	), enriched as (
		select f.*, coalesce(m.win_seq,0) as win_seq, coalesce(m.wallet_diamonds,0) as wallet_diamonds
		from filtered f
		left join window_meta m on (f.window_id_text <> '' and m.win_id = f.window_id_text)
			or (f.window_id_text = '' and m.win_name = f.window_name and m.grp_name = f.group_name)
	)`

	var overview dailyOverview
	var rawQuantity int64
	var rawCount int64
	err := db.QueryRow(ctx, baseCTE+`, distinct_wallets as (
		select distinct on (account_key) account_key, wallet_diamonds from enriched order by account_key, occurred_at desc, id desc
	)
	select count(*), coalesce(sum(quantity),0)::bigint,
		(select count(*) from distinct_wallets),
		coalesce((select trim_scale(sum(wallet_diamonds))::text from distinct_wallets),'0'),
		coalesce(sum(lottery_joins),0)::bigint, coalesce(sum(lottery_wins),0)::bigint,
		coalesce(trim_scale(sum(lottery_earned))::text,'0'), coalesce(trim_scale(sum(lottery_spent))::text,'0'),
		coalesce(sum(red_joins),0)::bigint, coalesce(sum(red_wins),0)::bigint,
		coalesce(trim_scale(sum(red_earned))::text,'0'), coalesce(trim_scale(sum(red_spent))::text,'0')
	from enriched`, arguments...).Scan(
		&rawCount, &rawQuantity,
		&overview.AccountCount, &overview.WalletDiamonds,
		&overview.LotteryParticipations, &overview.LotteryWins, &overview.LotteryEarned, &overview.LotterySpent,
		&overview.RedpacketParticipations, &overview.RedpacketWins, &overview.RedpacketEarned, &overview.RedpacketSpent,
	)
	if err != nil {
		return nil, nil, 0, 0, err
	}

	total := rawCount
	if byAccount {
		total = overview.AccountCount
	}
	if total == 0 {
		return &overview, []historyRecord{}, 0, 0, nil
	}

	order := dailyOrderClause(query, byAccount)
	limitArg := len(arguments) + 1
	offsetArg := len(arguments) + 2
	var sqlText string
	if byAccount {
		sqlText = baseCTE + `, aggregated as (
			select max(occurred_at) as occurred_at, group_name, max(window_name) as window_name,
				max(window_id_text) as window_id_text, max(win_seq) as win_seq, max(wallet_diamonds) as wallet_diamonds,
				min(stat_date) as first_active_date, max(stat_date) as last_active_date,
				sum(quantity)::bigint as quantity,
				sum(lottery_joins)::bigint as lottery_joins, sum(lottery_wins)::bigint as lottery_wins,
				sum(lottery_earned) as lottery_earned, sum(lottery_spent) as lottery_spent,
				sum(red_joins)::bigint as red_joins, sum(red_wins)::bigint as red_wins,
				sum(red_earned) as red_earned, sum(red_spent) as red_spent,
				sum(physical_count)::bigint as physical_count
			from enriched group by account_key, group_name
		)
		select 'daily'::text, occurred_at, group_name, '直播活动账号汇总'::text, quantity,
			jsonb_build_object(
				'source','liveActivity','granularity','account',
				'window_id',nullif(window_id_text,''),'window_seq',nullif(win_seq,0),
				'window_name',window_name,'group_name',group_name,
				'first_active_date',first_active_date,'last_active_date',last_active_date,
				'lottery_participant_count',lottery_joins,'lottery_win_count',lottery_wins,
				'lottery_win_diamond_count',trim_scale(lottery_earned),'lottery_spend_diamond_count',trim_scale(lottery_spent),
				'red_bag_participant_count',red_joins,'red_bag_win_count',red_wins,
				'red_bag_win_diamond_count',trim_scale(red_earned),'red_bag_spend_diamond_count',trim_scale(red_spent),
				'wallet_diamonds',trim_scale(wallet_diamonds),'physical_count',physical_count
			)
		from aggregated order by ` + order + fmt.Sprintf(" limit $%d offset $%d", limitArg, offsetArg)
	} else {
		sqlText = baseCTE + `
		select 'daily'::text, occurred_at, group_name, item, quantity,
			coalesce(legacy_details,'{}'::jsonb) || jsonb_strip_nulls(jsonb_build_object(
				'date',stat_date,'window_seq',nullif(win_seq,0),'wallet_diamonds',trim_scale(wallet_diamonds)
			))
		from enriched order by ` + order + fmt.Sprintf(" limit $%d offset $%d", limitArg, offsetArg)
	}

	rows, err := db.Query(ctx, sqlText, append(arguments, pageSize, (page-1)*pageSize)...)
	if err != nil {
		return nil, nil, 0, 0, err
	}
	defer rows.Close()
	records := make([]historyRecord, 0, pageSize)
	for rows.Next() {
		var record historyRecord
		if err := rows.Scan(&record.Kind, &record.OccurredAt, &record.Group, &record.Item, &record.Quantity, &record.LegacyDetails); err != nil {
			return nil, nil, 0, 0, err
		}
		records = append(records, record)
	}
	if err := rows.Err(); err != nil {
		return nil, nil, 0, 0, err
	}
	_ = userID
	return &overview, records, total, rawQuantity, nil
}

func (s *server) queryWinningOverview(ctx context.Context, filter string, arguments []any) (*winningOverview, error) {
	var overview winningOverview
	err := s.db.QueryRow(ctx, `with selected as (
		select legacy_details->>'task_type' as task_type,
			legacy_details->>'prize_kind' as prize_kind,
			legacy_details->>'prize_name' as prize_name,
			quantity,
			case when legacy_details->>'gift_unit_diamond' ~ '^[0-9]+(\\.[0-9]+)?$'
				then (legacy_details->>'gift_unit_diamond')::numeric else 0 end as unit_diamond
		`+filter+`
	)
	select coalesce(trim_scale(sum(
			case when prize_kind='diamond' or prize_name='钻石' then quantity::numeric
				when prize_kind='gift' then quantity::numeric * unit_diamond
				else 0 end
		))::text,'0'),
		count(*) filter (where coalesce(task_type,'lottery') <> 'redBag'),
		count(*) filter (where task_type = 'redBag'),
		coalesce(sum(quantity) filter (where prize_kind = 'item'),0)::bigint
	from selected`, arguments...).Scan(
		&overview.TotalDiamonds, &overview.LotteryCount, &overview.RedBagCount, &overview.PhysicalCount,
	)
	return &overview, err
}

func enrichHistoryWindowMeta(ctx context.Context, db pgx.Tx, userID int64, records []historyRecord) {
	_ = ctx
	_ = db
	_ = userID
	for i := range records {
		if len(records[i].LegacyDetails) == 0 {
			continue
		}
		var details map[string]any
		if json.Unmarshal(records[i].LegacyDetails, &details) == nil && details != nil {
			records[i].LegacyDetails, _ = json.Marshal(details)
		}
	}
}
