package main

import (
	"context"
	"encoding/json"
	"errors"
	"log"
	"net/http"
	"strconv"

	"github.com/jackc/pgx/v5"
)

const exceptionTagsStoreKey = "exceptionTags"

const (
	exceptionTagCaptcha             = "captcha"
	exceptionTagMuted               = "muted"
	exceptionTagOffline             = "offline"
	exceptionTagMissingLottery      = "missingLottery"
	exceptionTagInsufficientBalance = "insufficientBalance"
)

var exceptionTagSettings = map[string]string{
	exceptionTagCaptcha:             "tagOnCaptcha",
	exceptionTagMuted:               "tagOnMutedAccount",
	exceptionTagOffline:             "tagOnOffline",
	exceptionTagMissingLottery:      "tagOnMissingLottery",
	exceptionTagInsufficientBalance: "tagOnInsufficientBalance",
}

func normalizeExceptionTag(tag string) bool {
	_, ok := exceptionTagSettings[tag]
	return ok
}

// The original browser service tags are best-effort: a tag failure never
// changes the lottery decision that produced the exception.
func (s *server) tagExceptionWindowBestEffort(ctx context.Context, username string, windowID int64, tag string) {
	if s == nil || s.db == nil || windowID <= 0 || !normalizeExceptionTag(tag) {
		return
	}
	var enabled bool
	err := s.db.QueryRow(ctx, `select (value->$2::text) is distinct from 'false'::jsonb
		from diagnostics where username=$1`, username, exceptionTagSettings[tag]).Scan(&enabled)
	if errors.Is(err, pgx.ErrNoRows) {
		enabled = true
	} else if err != nil {
		log.Printf("read exception tag setting: %v", err)
		return
	}
	if !enabled {
		return
	}
	window := strconv.FormatInt(windowID, 10)
	_, err = s.db.Exec(ctx, `insert into json_store(username,store_key,value)
		values ($1,$2,jsonb_build_object($3::text,jsonb_build_array($4::text)))
		on conflict(username,store_key) do update set value=case
			when jsonb_typeof(json_store.value)<>'object'
				then jsonb_build_object($3::text,jsonb_build_array($4::text))
			when jsonb_typeof(json_store.value->$3)='array' and (json_store.value->$3) ? $4
				then json_store.value
			when jsonb_typeof(json_store.value->$3)='array'
				then jsonb_set(json_store.value,array[$3::text],(json_store.value->$3)||jsonb_build_array($4::text),true)
			else jsonb_set(json_store.value,array[$3::text],jsonb_build_array($4::text),true)
		end,updated_at=now()`,
		username, exceptionTagsStoreKey, window, tag)
	if err != nil {
		log.Printf("write exception tag for window %d: %v", windowID, err)
	}
}

func (s *server) readExceptionTags(ctx context.Context, username string) (map[int64][]string, error) {
	tags := make(map[int64][]string)
	var raw []byte
	err := s.db.QueryRow(ctx, `select value from json_store where username=$1 and store_key=$2`,
		username, exceptionTagsStoreKey).Scan(&raw)
	if errors.Is(err, pgx.ErrNoRows) {
		return tags, nil
	}
	if err != nil {
		return nil, err
	}
	var values map[string][]string
	if json.Unmarshal(raw, &values) != nil {
		return tags, nil
	}
	for window, list := range values {
		id, err := strconv.ParseInt(window, 10, 64)
		if err != nil || id <= 0 {
			continue
		}
		seen := make(map[string]bool, len(list))
		for _, tag := range list {
			if normalizeExceptionTag(tag) && !seen[tag] {
				tags[id] = append(tags[id], tag)
				seen[tag] = true
			}
		}
	}
	return tags, nil
}

func (s *server) clearExceptionTags(w http.ResponseWriter, r *http.Request) {
	if _, err := s.db.Exec(r.Context(), `delete from json_store where username=$1 and store_key=$2`,
		who(r), exceptionTagsStoreKey); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200})
}
