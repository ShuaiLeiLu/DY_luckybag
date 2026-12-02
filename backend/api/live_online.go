package main

import (
	"encoding/json"
	"errors"
	"math"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5"
)

const (
	defaultOnlineRefreshEnabled     = true
	defaultOnlineRefreshConcurrency = 10
)

func (s *server) onlineRefreshTargets(w http.ResponseWriter, r *http.Request) {
	rows, err := s.db.Query(r.Context(), `select distinct web_rid
		from collected_bag_rooms
		where user_id=$1 and end_time>$2
		order by web_rid`, currentUser(r).UserID, time.Now().Unix())
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	webRIDs := []string{}
	for rows.Next() {
		var webRID string
		if err := rows.Scan(&webRID); err != nil {
			serverError(w, err)
			return
		}
		webRIDs = append(webRIDs, webRID)
	}
	if err := rows.Err(); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: map[string]any{"webRids": webRIDs}})
}

func (s *server) reportOnlineTotal(w http.ResponseWriter, r *http.Request) {
	values, ok := body(r)["items"].([]any)
	if !ok {
		write(w, response{Code: 400, Message: "在线人数上报格式无效"})
		return
	}
	type sample struct {
		webRID      string
		onlineTotal int64
	}
	samples := make([]sample, 0, len(values))
	for _, value := range values {
		item, ok := value.(map[string]any)
		if !ok {
			write(w, response{Code: 400, Message: "在线人数上报格式无效"})
			return
		}
		webRID, ok := item["webRid"].(string)
		if !ok || webRID == "" || len(webRID) > 120 || !historyText(webRID, 120) {
			write(w, response{Code: 400, Message: "在线人数房间编号无效"})
			return
		}
		onlineTotal, ok := readOnlineCount(item["onlineTotal"])
		if !ok {
			write(w, response{Code: 400, Message: "在线人数必须是非负整数"})
			return
		}
		samples = append(samples, sample{webRID: webRID, onlineTotal: onlineTotal})
	}
	if len(samples) == 0 {
		write(w, response{Code: 200})
		return
	}
	now := time.Now().Unix()
	for _, item := range samples {
		if _, err := s.db.Exec(r.Context(), `update collected_bag_rooms
			set online_total=$3 where user_id=$1 and web_rid=$2 and end_time>$4`,
			currentUser(r).UserID, item.webRID, item.onlineTotal, now); err != nil {
			serverError(w, err)
			return
		}
	}
	write(w, response{Code: 200})
}

func readOnlineCount(value any) (int64, bool) {
	return readNonnegativeInt(value)
}

func (s *server) clientConfig(w http.ResponseWriter, r *http.Request) {
	enabled, concurrency := defaultOnlineRefreshEnabled, defaultOnlineRefreshConcurrency
	var raw []byte
	err := s.db.QueryRow(r.Context(), `select value from diagnostics where username=$1`, who(r)).Scan(&raw)
	if err != nil && !errors.Is(err, pgx.ErrNoRows) {
		serverError(w, err)
		return
	}
	if err == nil {
		var settings map[string]any
		if json.Unmarshal(raw, &settings) == nil {
			if value, present := settings["onlineCountEnabled"]; present {
				if boolean, ok := value.(bool); ok {
					enabled = boolean
				}
			}
			if value, present := settings["onlineCountConcurrency"]; present {
				if number, ok := onlineRefreshConcurrency(value); ok {
					concurrency = number
				}
			}
		}
	}
	write(w, response{Code: 200, Data: map[string]any{
		"onlineRefresh": map[string]any{"enabled": enabled, "concurrency": concurrency},
	}})
}

func onlineRefreshConcurrency(value any) (int, bool) {
	number, ok := readNonnegativeFloat(value)
	if !ok || number <= 0 {
		return 0, false
	}
	return min(20, max(1, int(math.Floor(number)))), true
}
