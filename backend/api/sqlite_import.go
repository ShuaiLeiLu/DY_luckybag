package main

import (
	"bytes"
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"

	_ "modernc.org/sqlite"
)

const maxSQLiteBackupBytes = 16 << 20
const maxSQLiteRows = 10_000

var legacyTables = []struct {
	name, kind, columns string
}{
	{"history", "daily", "id,account_code,account_nickname,seq,window_name,group_name,date,lottery_participant_count,lottery_win_count,lottery_spend_diamond_count,lottery_win_diamond_count,red_bag_participant_count,red_bag_win_count,red_bag_win_diamond_count,red_bag_spend_diamond_count,physical_count,diamond_count,create_time,update_time,upload_time"},
	{"winning_detail", "winning", "id,detail_key,account_code,account_nickname,seq,window_name,group_name,task_type,activity_id,room_id,web_rid,room_title,anchor_id,anchor_name,participation_command,prize_name,prize_count,win_time,room_enter_time,room_duration_ms,create_time"},
	{"gift_send_record", "gift", "id,record_key,batch_key,account_code,account_nickname,seq,window_id,window_name,group_name,room_id,web_rid,room_title,anchor_name,anchor_home_url,gift_id,gift_name,gift_image_url,unit_diamond,value_source,sent_at,send_date,create_time"},
	{"gift_send_batch", "gift_batch", "id,batch_key,room_url,room_id,web_rid,room_title,anchor_name,gift_filter,window_count,total_count,total_diamond,unknown_value_count,started_at,finished_at,create_time"},
}

func (s *server) importSQLite(w http.ResponseWriter, request *http.Request) {
	if request.Header.Get("Content-Type") != "application/vnd.sqlite3" {
		write(w, response{Code: 415, Message: "请选择 SQLite 备份文件"})
		return
	}
	ctx, cancel := context.WithTimeout(request.Context(), 25*time.Second)
	defer cancel()
	file, err := os.CreateTemp("", "zhisuan-migration-*.db")
	if err != nil {
		serverError(w, err)
		return
	}
	defer os.Remove(file.Name())
	upload := http.MaxBytesReader(w, request.Body, maxSQLiteBackupBytes)
	defer upload.Close()
	header := make([]byte, 100)
	_, err = io.ReadFull(upload, header)
	if err != nil || !bytes.Equal(header[:16], []byte("SQLite format 3\x00")) || (header[18] != 1 && header[18] != 2) || (header[19] != 1 && header[19] != 2) {
		file.Close()
		write(w, response{Code: 400, Message: "文件不是有效的 SQLite 备份"})
		return
	}
	if header[18] != 1 || header[19] != 1 {
		file.Close()
		write(w, response{Code: 422, Message: "不能导入依赖 WAL 的数据库，请先生成单文件 SQLite 备份"})
		return
	}
	_, copyErr := io.Copy(file, io.MultiReader(bytes.NewReader(header), upload))
	closeErr := file.Close()
	var oversized *http.MaxBytesError
	if errors.As(copyErr, &oversized) {
		write(w, response{Code: 413, Message: "SQLite 备份超过 16 MiB"})
		return
	}
	if err := errors.Join(copyErr, closeErr); err != nil {
		serverError(w, err)
		return
	}
	records, err := readSQLiteBackup(ctx, file.Name())
	if err != nil {
		if ctx.Err() != nil {
			write(w, response{Code: 408, Message: "读取 SQLite 备份超时，未导入任何记录"})
		} else {
			write(w, response{Code: 422, Message: err.Error()})
		}
		return
	}
	s.saveHistory(w, request.WithContext(ctx), records)
}

func readSQLiteBackup(ctx context.Context, name string) ([]historyRecord, error) {
	location := url.URL{Scheme: "file", Path: filepath.ToSlash(name), RawQuery: "mode=ro&immutable=1&_pragma=query_only(1)&_pragma=trusted_schema(0)"}
	db, err := sql.Open("sqlite", location.String())
	if err != nil {
		return nil, errors.New("无法打开 SQLite 备份")
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	var records []historyRecord
	for _, table := range legacyTables {
		columns := strings.Split(table.columns, ",")
		var kind string
		if err := db.QueryRowContext(ctx, `select type from pragma_table_list where schema='main' and name=?`, table.name).Scan(&kind); err != nil || kind != "table" {
			return nil, fmt.Errorf("缺少旧版 SQLite 数据表 %s，或该对象不是普通表", table.name)
		}
		rows, err := db.QueryContext(ctx, "select "+table.columns+" from main."+table.name+" order by id limit ?", maxSQLiteRows-len(records)+1)
		if err != nil {
			return nil, fmt.Errorf("表 %s 的结构与旧版 SQLite 备份不匹配", table.name)
		}
		for rows.Next() {
			if len(records) == maxSQLiteRows {
				rows.Close()
				return nil, errors.New("备份超过 10,000 条记录，未导入任何记录")
			}
			values := make([]any, len(columns))
			pointers := make([]any, len(columns))
			for index := range values {
				pointers[index] = &values[index]
			}
			if err := rows.Scan(pointers...); err != nil {
				rows.Close()
				return nil, fmt.Errorf("无法读取表 %s", table.name)
			}
			details := make(map[string]any, len(columns))
			for index, value := range values {
				switch field := value.(type) {
				case nil, int64, float64:
				case string:
					if len(field) > 8192 || !utf8.ValidString(field) || strings.ContainsRune(field, 0) {
						rows.Close()
						return nil, fmt.Errorf("表 %s 包含超长或无效的文本", table.name)
					}
				default:
					rows.Close()
					return nil, fmt.Errorf("表 %s 包含不支持的数据类型", table.name)
				}
				details[columns[index]] = value
			}
			record, err := legacyHistoryRecord(table.kind, details)
			if err != nil {
				rows.Close()
				return nil, fmt.Errorf("表 %s 第 %v 条记录：%w", table.name, details["id"], err)
			}
			records = append(records, record)
		}
		rowErr := rows.Err()
		rows.Close()
		if rowErr != nil {
			return nil, fmt.Errorf("无法完整读取表 %s", table.name)
		}
	}
	return records, nil
}

var legacyZone = time.FixedZone("UTC+08", 8*60*60)

func legacyTime(value any) time.Time {
	text := fmt.Sprint(value)
	for _, format := range []string{"20060102", "2006-01-02", "2006-01-02 15:04:05"} {
		if parsed, err := time.ParseInLocation(format, text, legacyZone); err == nil && parsed.Year() >= 1970 {
			return parsed.UTC()
		}
	}
	if parsed, err := time.Parse(time.RFC3339, text); err == nil && parsed.Year() >= 1970 {
		return parsed.UTC()
	}
	if raw, err := strconv.ParseInt(text, 10, 64); err == nil && raw > 0 {
		if len(text) >= 12 && len(text) <= 14 {
			return time.UnixMilli(raw).UTC()
		}
		if len(text) >= 9 && len(text) <= 11 {
			return time.Unix(raw, 0).UTC()
		}
	}
	return time.Time{}
}

func legacyHistoryRecord(kind string, data map[string]any) (historyRecord, error) {
	text := func(key string) string {
		value, _ := data[key].(string)
		return strings.TrimSpace(value)
	}
	quantity := func(key string) (int64, error) {
		if data[key] == nil {
			return 0, nil
		}
		value, err := strconv.ParseInt(fmt.Sprint(data[key]), 10, 64)
		if err != nil || value < 0 || value > 1_000_000_000 {
			return 0, errors.New("数量不是有效的非负整数")
		}
		return value, nil
	}
	record := historyRecord{Kind: kind, Group: text("group_name")}
	var dateKeys []string
	var countKeys []string
	switch kind {
	case "daily":
		dateKeys, countKeys = []string{"date", "create_time"}, []string{"lottery_win_count", "red_bag_win_count"}
		record.Item = text("account_nickname")
		if record.Item == "" {
			record.Item = "日报"
		}
	case "winning":
		dateKeys, countKeys = []string{"win_time"}, []string{"prize_count"}
		record.Item = text("prize_name")
		if record.Item == "" {
			record.Item = "中奖记录"
		}
	case "gift":
		dateKeys, countKeys = []string{"sent_at"}, nil
		record.Quantity = 1
		record.Item = text("gift_name")
		if record.Item == "" {
			record.Item = "礼物记录"
		}
	case "gift_batch":
		dateKeys, countKeys = []string{"started_at", "finished_at", "create_time"}, []string{"total_count"}
		record.Item = text("room_title")
		if record.Item == "" {
			record.Item = "礼物批次"
		}
	}
	for _, key := range dateKeys {
		if record.OccurredAt = legacyTime(data[key]); !record.OccurredAt.IsZero() {
			break
		}
	}
	if record.OccurredAt.IsZero() || record.OccurredAt.Year() > 9999 {
		return record, errors.New("时间字段缺失或无法识别")
	}
	for _, key := range countKeys {
		count, err := quantity(key)
		if err != nil {
			return record, err
		}
		record.Quantity += count
	}
	encoded, err := json.Marshal(data)
	if err != nil {
		return record, errors.New("记录无法转换为 JSON")
	}
	record.LegacyDetails = encoded
	return record, nil
}
