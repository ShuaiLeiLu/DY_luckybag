package main

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
)

const accountExpireTimeKey = "account_expire_time"

func defaultAccountExpireTime() int64 {
	return time.Now().Add(365 * 24 * time.Hour).UnixMilli()
}

func (s *server) readUserExpireTime(ctx context.Context, username string) int64 {
	if s == nil || s.db == nil || username == "" {
		return defaultAccountExpireTime()
	}
	var raw []byte
	err := s.db.QueryRow(ctx, `select value from json_store where username=$1 and store_key=$2`, username, accountExpireTimeKey).Scan(&raw)
	if err == nil {
		var millis int64
		if json.Unmarshal(raw, &millis) == nil && millis > 0 {
			return millis
		}
	}
	return defaultAccountExpireTime()
}

func (s *server) writeUserExpireTime(ctx context.Context, username string, expireTime int64) error {
	if s == nil || s.db == nil || username == "" {
		return nil
	}
	encoded, _ := json.Marshal(expireTime)
	_, err := s.db.Exec(ctx, `insert into json_store(username,store_key,value) values($1,$2,$3)
		on conflict(username,store_key) do update set value=excluded.value,updated_at=now()`,
		username, accountExpireTimeKey, json.RawMessage(encoded))
	return err
}

func (s *server) initUserExpireTime(ctx context.Context, username, inviteCode string) int64 {
	duration := 365 * 24 * time.Hour
	if inviteCode != "" {
		duration = 365 * 24 * time.Hour
	}
	expireTime := time.Now().Add(duration).UnixMilli()
	_ = s.writeUserExpireTime(ctx, username, expireTime)
	return expireTime
}

func (s *server) unbindByCredentials(w http.ResponseWriter, request *http.Request) {
	var input credentials
	if err := decode(request, &input); err != nil || !validUser.MatchString(username(input)) || len(input.Password) < 6 || len(input.Password) > 72 {
		write(w, response{Code: 400, Message: "用户名或密码格式不正确"})
		return
	}
	var userID int64
	var digest, salt string
	err := s.db.QueryRow(request.Context(), `select id,password_hash,salt from users where username=$1`, username(input)).Scan(&userID, &digest, &salt)
	if errors.Is(err, pgx.ErrNoRows) || (err == nil && !verifyPassword(input.Password, digest, salt)) {
		write(w, response{Code: 401, Message: "用户名或密码错误"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	tx, err := s.db.Begin(request.Context())
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(request.Context())
	if err := stopLiveLotteryMembers(request.Context(), tx, "user_id=$1", userID); err != nil {
		serverError(w, err)
		return
	}
	if _, err := tx.Exec(request.Context(), `delete from local_sessions where user_id=$1`, userID); err != nil {
		serverError(w, err)
		return
	}
	if err := tx.Commit(request.Context()); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Message: "账号重置成功，请重新登录", Data: true})
}

func (s *server) activateInvite(w http.ResponseWriter, request *http.Request) {
	values := body(request)
	password, _ := values["password"].(string)
	inviteCode, _ := values["inviteCode"].(string)
	inviteCode = strings.TrimSpace(inviteCode)
	if len(password) < 6 || len(password) > 72 || inviteCode == "" || len(inviteCode) > 128 {
		write(w, response{Code: 400, Message: "请输入当前账号密码与有效的邀请码"})
		return
	}
	account := currentUser(request)
	var digest, salt string
	if err := s.db.QueryRow(request.Context(), `select password_hash,salt from users where id=$1`, account.UserID).Scan(&digest, &salt); err != nil {
		serverError(w, err)
		return
	}
	if !verifyPassword(password, digest, salt) {
		write(w, response{Code: 401, Message: "当前账号密码错误"})
		return
	}
	base := max(time.Now().UnixMilli(), s.readUserExpireTime(request.Context(), account.UserName))
	nextExpire := base + int64((30 * 24 * time.Hour).Milliseconds())
	if err := s.writeUserExpireTime(request.Context(), account.UserName, nextExpire); err != nil {
		serverError(w, err)
		return
	}
	account.ExpireTime = nextExpire
	write(w, response{Code: 200, Message: "邀请码激活成功", Data: account})
}

func (s *server) unbindRule(w http.ResponseWriter, _ *http.Request) {
	write(w, response{Code: 200, Data: map[string]any{
		"deductHours":        2,
		"minIntervalMinutes": 30,
		"windowHours":        24,
		"maxCount":           3,
		"ruleVersion":        1,
	}})
}

func (s *server) unbindDevice(w http.ResponseWriter, request *http.Request) {
	values := body(request)
	password, _ := values["password"].(string)
	if len(password) < 6 || len(password) > 72 {
		write(w, response{Code: 400, Message: "请输入当前账号密码"})
		return
	}
	account := currentUser(request)
	var digest, salt string
	if err := s.db.QueryRow(request.Context(), `select password_hash,salt from users where id=$1`, account.UserID).Scan(&digest, &salt); err != nil {
		serverError(w, err)
		return
	}
	if !verifyPassword(password, digest, salt) {
		write(w, response{Code: 401, Message: "登录密码错误"})
		return
	}
	currentExpire := s.readUserExpireTime(request.Context(), account.UserName)
	nextExpire := max(time.Now().UnixMilli(), currentExpire-int64((2*time.Hour).Milliseconds()))
	_ = s.writeUserExpireTime(request.Context(), account.UserName, nextExpire)
	tx, err := s.db.Begin(request.Context())
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(request.Context())
	if err := stopLiveLotteryMembers(request.Context(), tx, "user_id=$1", account.UserID); err != nil {
		serverError(w, err)
		return
	}
	if _, err := tx.Exec(request.Context(), `delete from local_sessions where user_id=$1`, account.UserID); err != nil {
		serverError(w, err)
		return
	}
	if err := tx.Commit(request.Context()); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Message: "设备解绑成功", Data: true})
}
