package main

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"strings"
	"time"
	"unicode/utf8"

	"github.com/jackc/pgx/v5"
)

type historyRecord struct {
	Kind          string          `json:"kind"`
	OccurredAt    time.Time       `json:"occurredAt"`
	Group         string          `json:"group"`
	Item          string          `json:"item"`
	Quantity      int64           `json:"quantity"`
	LegacyDetails json.RawMessage `json:"legacyDetails,omitempty"`
}

const historyPageSize = 25
const maxHistoryBatch = 1000

type historyQuerier interface {
	dailyQuerier
	Query(context.Context, string, ...any) (pgx.Rows, error)
}

func historyKind(kind string) bool {
	return kind == "daily" || kind == "winning" || kind == "gift" || kind == "gift_batch"
}

func historyText(value string, maxLength int) bool {
	return utf8.RuneCountInString(value) <= maxLength && !strings.ContainsRune(value, 0)
}

func decodeHistory(value any) ([]historyRecord, error) {
	items, ok := value.([]any)
	if !ok || len(items) == 0 || len(items) > maxHistoryBatch {
		return nil, errors.New("每次导入 1–1000 条记录")
	}
	records := make([]historyRecord, 0, len(items))
	for _, value := range items {
		item, ok := value.(map[string]any)
		if !ok {
			return nil, errors.New("记录必须是 JSON 对象")
		}
		kind, _ := item["kind"].(string)
		date, _ := item["occurredAt"].(string)
		group, _ := item["group"].(string)
		name, nameOK := item["item"].(string)
		number, numberOK := item["quantity"].(json.Number)
		quantity, quantityErr := number.Int64()
		occurredAt, dateErr := time.Parse(time.RFC3339, date)
		name, group = strings.TrimSpace(name), strings.TrimSpace(group)
		if !historyKind(kind) || dateErr != nil || !nameOK || name == "" || !historyText(name, 160) || !historyText(group, 120) || !numberOK || quantityErr != nil || quantity < 0 || quantity > 1_000_000_000 {
			return nil, errors.New("请检查记录类别、RFC 3339 时间、分组、名称和数量")
		}
		for key, field := range item {
			switch key {
			case "kind", "occurredAt", "item", "quantity":
			case "group":
				if _, ok := field.(string); !ok {
					return nil, errors.New("分组必须是文本")
				}
			default:
				return nil, errors.New("记录含有未定义字段")
			}
		}
		records = append(records, historyRecord{Kind: kind, OccurredAt: occurredAt.UTC().Truncate(time.Microsecond), Group: group, Item: name, Quantity: quantity})
	}
	return records, nil
}

func (s *server) importHistory(w http.ResponseWriter, request *http.Request) {
	records, err := decodeHistory(body(request)["records"])
	if err != nil {
		write(w, response{Code: 400, Message: err.Error()})
		return
	}
	s.saveHistory(w, request, records)
}

func legacyHistoryKey(record historyRecord) string {
	var field string
	switch record.Kind {
	case "winning":
		field = "detail_key"
	case "gift":
		field = "record_key"
	case "gift_batch":
		field = "batch_key"
	default:
		return ""
	}
	var details map[string]json.RawMessage
	var key string
	if json.Unmarshal(record.LegacyDetails, &details) != nil || json.Unmarshal(details[field], &key) != nil || strings.TrimSpace(key) == "" {
		return ""
	}
	return key
}

func (s *server) saveHistory(w http.ResponseWriter, request *http.Request, records []historyRecord) {
	if len(records) == 0 {
		write(w, response{Code: 200, Data: map[string]int64{"inserted": 0, "duplicates": 0}})
		return
	}
	ctx := request.Context()
	userID := currentUser(request).UserID
	transaction, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer transaction.Rollback(ctx)
	if _, err := transaction.Exec(ctx, `select id from users where id=$1 for no key update`, userID); err != nil {
		serverError(w, err)
		return
	}
	var inserted int64
	for _, record := range records {
		count, err := insertHistoryRecord(ctx, transaction, userID, record)
		if err != nil {
			serverError(w, err)
			return
		}
		inserted += count
	}
	if err := transaction.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: map[string]int64{"inserted": inserted, "duplicates": int64(len(records)) - inserted}})
}

func insertHistoryRecord(ctx context.Context, tx pgx.Tx, userID int64, record historyRecord) (int64, error) {
	encoded, err := json.Marshal(record)
	if err != nil {
		return 0, err
	}
	fingerprint := sha256.Sum256(encoded)
	result, err := tx.Exec(ctx, `insert into local_history(user_id,kind,fingerprint,occurred_at,group_name,item,quantity,legacy_details)
		select $1,$2,$3,$4,$5,$6,$7,$8
		where $9::text='' or not exists (
			select 1 from local_history where user_id=$1 and kind=$2 and (
				(kind='winning' and jsonb_typeof(legacy_details->'detail_key')='string'
				 and md5(legacy_details->>'detail_key')=md5($9) and (legacy_details->>'detail_key') collate "C"=$9)
				or (kind='gift' and jsonb_typeof(legacy_details->'record_key')='string'
				 and md5(legacy_details->>'record_key')=md5($9) and (legacy_details->>'record_key') collate "C"=$9)
				or (kind='gift_batch' and jsonb_typeof(legacy_details->'batch_key')='string'
				 and md5(legacy_details->>'batch_key')=md5($9) and (legacy_details->>'batch_key') collate "C"=$9)
			)
		) on conflict (user_id,kind,fingerprint) do nothing`,
		userID, record.Kind, fingerprint[:], record.OccurredAt, record.Group, record.Item, record.Quantity, record.LegacyDetails, legacyHistoryKey(record))
	return result.RowsAffected(), err
}

func (s *server) listHistory(w http.ResponseWriter, request *http.Request) {
	query := body(request)
	kind, _ := query["kind"].(string)
	group, _ := query["group"].(string)
	group = strings.TrimSpace(group)
	page := int64(1)
	if value := query["page"]; value != nil {
		parsed, ok := readID(value)
		if !ok || parsed > 100_000 {
			write(w, response{Code: 400, Message: "无效的页码"})
			return
		}
		page = parsed
	}
	pageSize, err := readHistoryPageSize(query)
	if err != nil {
		write(w, response{Code: 400, Message: err.Error()})
		return
	}
	if !historyKind(kind) || !historyText(group, 120) {
		write(w, response{Code: 400, Message: "无效的历史筛选条件"})
		return
	}
	start, end, err := historyDateRange(query)
	if err != nil {
		write(w, response{Code: 400, Message: err.Error()})
		return
	}
	ctx := request.Context()
	userID := currentUser(request).UserID
	filter, arguments, err := historyListFilters(query, userID, kind, group, start, end)
	if err != nil {
		write(w, response{Code: 400, Message: err.Error()})
		return
	}
	if kind == "daily" {
		tx, err := s.db.BeginTx(ctx, pgx.TxOptions{IsoLevel: pgx.RepeatableRead, AccessMode: pgx.ReadOnly})
		if err != nil {
			serverError(w, err)
			return
		}
		defer tx.Rollback(ctx)
		overview, records, total, quantity, err := queryDailyOverviewAndRows(ctx, tx, userID, filter, arguments, query, page, pageSize)
		if err != nil {
			serverError(w, err)
			return
		}
		var statistics []historyMetric
		if quantity >= 0 && (total > 0) {
			statistics, err = queryDailyStatistics(ctx, tx, filter, arguments)
			if err != nil {
				serverError(w, err)
				return
			}
		}
		write(w, response{Code: 200, Data: map[string]any{
			"records": records, "total": total, "quantity": quantity, "page": page, "pageSize": pageSize,
			"statistics": statistics, "dailyOverview": overview,
		}})
		return
	}
	var db historyQuerier = s.db
	var total, quantity int64
	if err := db.QueryRow(ctx, `select count(*),coalesce(sum(quantity),0)::bigint `+filter, arguments...).Scan(&total, &quantity); err != nil {
		serverError(w, err)
		return
	}
	var gifts *giftStatistics
	if kind == "gift" && total > 0 {
		gifts, err = s.giftStatistics(ctx, filter, arguments)
		if err != nil {
			serverError(w, err)
			return
		}
	}
	var winnings *winningStatistics
	var winOverview *winningOverview
	if kind == "winning" && total > 0 {
		winnings, err = s.winningStatistics(ctx, filter, arguments)
		if err != nil {
			serverError(w, err)
			return
		}
		winOverview, err = s.queryWinningOverview(ctx, filter, arguments)
		if err != nil {
			serverError(w, err)
			return
		}
	}
	order := "occurred_at desc,id desc"
	paging := fmt.Sprintf(" order by %s limit $%d offset $%d", order, len(arguments)+1, len(arguments)+2)
	rows, err := db.Query(ctx, `select kind,occurred_at,group_name,item,quantity,legacy_details `+filter+paging, append(arguments, pageSize, (page-1)*pageSize)...)
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	records := make([]historyRecord, 0, pageSize)
	for rows.Next() {
		var record historyRecord
		if err := rows.Scan(&record.Kind, &record.OccurredAt, &record.Group, &record.Item, &record.Quantity, &record.LegacyDetails); err != nil {
			serverError(w, err)
			return
		}
		records = append(records, record)
	}
	if err := rows.Err(); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: map[string]any{
		"records": records, "total": total, "quantity": quantity, "page": page, "pageSize": pageSize,
		"giftStatistics": gifts, "winningStatistics": winnings, "winningOverview": winOverview,
	}})
}

type historyTextFilter struct {
	key     string
	columns []string
	partial bool
}

var historyDetailFilters = map[string][]historyTextFilter{
	"daily": {
		{"accountCode", []string{"legacy_details->>'account_code'"}, false},
		{"accountNickName", []string{"legacy_details->>'account_nickname'"}, true},
	},
	"winning": {
		{"taskType", []string{"legacy_details->>'task_type'"}, false},
		{"keyword", []string{"coalesce(legacy_details->>'prize_name',item)", "legacy_details->>'room_title'", "legacy_details->>'anchor_name'"}, true},
	},
	"gift": {
		{"accountCode", []string{"legacy_details->>'account_code'"}, false},
		{"giftName", []string{"coalesce(legacy_details->>'gift_name',item)"}, true},
		{"keyword", []string{"coalesce(legacy_details->>'gift_name',item)", "legacy_details->>'room_title'", "legacy_details->>'anchor_name'", "legacy_details->>'room_id'", "legacy_details->>'web_rid'"}, true},
		{"roomKeyword", []string{"legacy_details->>'room_title'", "legacy_details->>'anchor_name'", "legacy_details->>'web_rid'", "legacy_details->>'room_id'"}, true},
		{"roomId", []string{"legacy_details->>'room_id'"}, false},
		{"webRid", []string{"legacy_details->>'web_rid'"}, false},
	},
}

func historyListFilters(query map[string]any, userID int64, kind, group string, start, end *time.Time) (string, []any, error) {
	var groups []string
	if value := query["groupNames"]; value != nil {
		items, ok := value.([]any)
		if !ok {
			return "", nil, errors.New("分组列表无效")
		}
		for _, item := range items {
			name, ok := item.(string)
			if !ok || !historyText(name, 120) {
				return "", nil, errors.New("分组列表无效")
			}
			if name != "" {
				groups = append(groups, name)
			}
		}
	}
	if len(groups) > 0 {
		group = ""
	}
	relation := "local_history"
	if kind == "daily" {
		relation = "local_daily_history"
	}
	filter := "from " + relation + ` where user_id=$1 and kind=$2 and ($3='' or group_name=$3)
		and ($4::timestamptz is null or occurred_at >= $4)
		and ($5::timestamptz is null or occurred_at < $5)`
	arguments := []any{userID, kind, group, start, end}
	if len(groups) > 0 {
		arguments = append(arguments, groups)
		filter += fmt.Sprintf(" and group_name=any($%d::text[])", len(arguments))
	}
	fields := historyDetailFilters[kind]
	if len(fields) > 0 {
		fields = append([]historyTextFilter{{"windowName", []string{"legacy_details->>'window_name'"}, false}}, fields...)
	}
	for _, field := range fields {
		value := query[field.key]
		if value == nil {
			continue
		}
		text, ok := value.(string)
		text = strings.TrimSpace(text)
		if !ok || !historyText(text, 120) {
			return "", nil, errors.New("无效的历史筛选条件")
		}
		if text == "" {
			continue
		}
		operator := " = "
		if field.partial {
			operator = " ILIKE "
			text = "%" + text + "%"
		}
		arguments = append(arguments, text)
		placeholder := fmt.Sprintf("$%d", len(arguments))
		conditions := make([]string, 0, len(field.columns))
		for _, column := range field.columns {
			conditions = append(conditions, "("+column+")"+operator+placeholder)
		}
		filter += " and (" + strings.Join(conditions, " or ") + ")"
	}
	return filter, arguments, nil
}
