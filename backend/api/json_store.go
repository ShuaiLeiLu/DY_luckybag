package main

import (
	"encoding/json"
	"errors"
	"net/http"
	"strings"

	"github.com/jackc/pgx/v5"
)

func (s *server) diagnosticsGet(w http.ResponseWriter, r *http.Request) {
	var data []byte
	err := s.db.QueryRow(r.Context(), "select value from diagnostics where username=$1", who(r)).Scan(&data)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 200, Data: map[string]any{}})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: json.RawMessage(data)})
}

func (s *server) diagnosticsSet(w http.ResponseWriter, r *http.Request) {
	value, ok := body(r)["value"].(map[string]any)
	if !ok {
		write(w, response{Code: 400, Message: "诊断设置必须是 JSON 对象"})
		return
	}
	_, err := s.db.Exec(r.Context(), "insert into diagnostics(username,value) values($1,$2) on conflict(username) do update set value=excluded.value,updated_at=now()", who(r), value)
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: value})
}

func storeKey(w http.ResponseWriter, r *http.Request) (string, bool) {
	key, ok := body(r)["key"].(string)
	if !ok || len(key) == 0 || len(key) > 256 || strings.ContainsRune(key, 0) {
		write(w, response{Code: 400, Message: "无效的存储键"})
		return "", false
	}
	return key, true
}

func (s *server) jsonGet(w http.ResponseWriter, r *http.Request) {
	key, ok := storeKey(w, r)
	if !ok {
		return
	}
	var data []byte
	err := s.db.QueryRow(r.Context(), "select value from json_store where username=$1 and store_key=$2", who(r), key).Scan(&data)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 200})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: json.RawMessage(data)})
}

func (s *server) jsonSet(w http.ResponseWriter, r *http.Request) {
	key, ok := storeKey(w, r)
	if !ok {
		return
	}
	value, supplied := body(r)["value"]
	if !supplied {
		write(w, response{Code: 400, Message: "缺少存储值"})
		return
	}
	data, err := json.Marshal(value)
	if err != nil {
		write(w, response{Code: 400, Message: "无效的存储值"})
		return
	}
	_, err = s.db.Exec(r.Context(), "insert into json_store(username,store_key,value) values($1,$2,$3) on conflict(username,store_key) do update set value=excluded.value,updated_at=now()", who(r), key, json.RawMessage(data))
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: json.RawMessage(data)})
}

func (s *server) jsonDelete(w http.ResponseWriter, r *http.Request) {
	key, ok := storeKey(w, r)
	if !ok {
		return
	}
	_, err := s.db.Exec(r.Context(), "delete from json_store where username=$1 and store_key=$2", who(r), key)
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200})
}
