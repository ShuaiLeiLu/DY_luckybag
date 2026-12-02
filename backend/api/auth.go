package main

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/http"
	"regexp"
	"strings"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
	"golang.org/x/crypto/bcrypt"
)

type credentials struct {
	UserName   string `json:"userName"`
	Username   string `json:"username"`
	Password   string `json:"password"`
	InviteCode string `json:"inviteCode"`
}

type localUser struct {
	UserID     int64  `json:"userId"`
	UserName   string `json:"userName"`
	ExpireTime int64  `json:"expireTime"`
}

type identityKey struct{}

var validUser = regexp.MustCompile(`^[A-Za-z0-9]{6,20}$`)
var validDesktopProfile = regexp.MustCompile(`^[a-f0-9]{64}$`)
var errSession = errors.New("invalid local session")

const taskConcurrencyKey = "task_runtime_concurrency"

func username(input credentials) string {
	if input.UserName != "" {
		return strings.TrimSpace(input.UserName)
	}
	return strings.TrimSpace(input.Username)
}

func tokenDigest(token string) []byte {
	digest := sha256.Sum256([]byte(token))
	return digest[:]
}

func bearer(request *http.Request) string {
	scheme, token, ok := strings.Cut(request.Header.Get("Authorization"), " ")
	if !ok || !strings.EqualFold(scheme, "Bearer") || len(token) != 43 {
		return ""
	}
	return token
}

func currentUser(request *http.Request) localUser {
	return request.Context().Value(identityKey{}).(localUser)
}

func (s *server) authenticate(request *http.Request) (localUser, error) {
	var account localUser
	token := bearer(request)
	if token == "" {
		return account, errSession
	}
	err := s.db.QueryRow(request.Context(), `select users.id,users.username
		from local_sessions join users on users.id=local_sessions.user_id
		where token_hash=$1 and expires_at>now()`, tokenDigest(token)).Scan(&account.UserID, &account.UserName)
	if errors.Is(err, pgx.ErrNoRows) {
		return account, errSession
	}
	return account, err
}

func (s *server) register(w http.ResponseWriter, request *http.Request) {
	var input credentials
	if err := decode(request, &input); err != nil || !validUser.MatchString(username(input)) || len(input.Password) < 6 || len(input.Password) > 72 {
		write(w, response{Code: 400, Message: "用户名须为 6–20 位字母或数字，密码须为 6–20 个字符"})
		return
	}
	inviteCode := strings.TrimSpace(input.InviteCode)
	if len(inviteCode) > 64 {
		write(w, response{Code: 400, Message: "邀请码格式不正确"})
		return
	}
	digest, err := bcrypt.GenerateFromPassword([]byte(input.Password), bcrypt.DefaultCost)
	if err != nil {
		serverError(w, err)
		return
	}
	account := localUser{UserName: username(input)}
	err = s.db.QueryRow(request.Context(), `insert into users(username,password_hash,salt)
		values($1,$2,'') returning id`, account.UserName, string(digest)).Scan(&account.UserID)
	var databaseError *pgconn.PgError
	if errors.As(err, &databaseError) && databaseError.Code == "23505" {
		write(w, response{Code: 409, Message: "用户名已存在"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	account.ExpireTime = s.initUserExpireTime(request.Context(), account.UserName, inviteCode)
	write(w, response{Code: 200, Message: "注册成功，请登录", Data: account})
}

func verifyPassword(password, digest, salt string) bool {
	if salt == "" {
		return bcrypt.CompareHashAndPassword([]byte(digest), []byte(password)) == nil
	}
	legacy := sha256.Sum256([]byte(salt + "\x00" + password))
	return subtle.ConstantTimeCompare([]byte(digest), []byte(hex.EncodeToString(legacy[:]))) == 1
}

func (s *server) login(w http.ResponseWriter, request *http.Request) {
	var input credentials
	if err := decode(request, &input); err != nil || !validUser.MatchString(username(input)) || len(input.Password) == 0 || len(input.Password) > 72 {
		write(w, response{Code: 400, Message: "无效的账号或密码"})
		return
	}
	profile := request.Header.Get("X-Zhisuan-Desktop-Profile")
	if profile != "" && !validDesktopProfile.MatchString(profile) {
		write(w, response{Code: 400, Message: "无效的桌面资料标识"})
		return
	}
	var account localUser
	var digest, salt string
	var taskConcurrency json.RawMessage
	err := s.db.QueryRow(request.Context(), `select u.id,u.username,u.password_hash,u.salt,
		coalesce(v.value, 'null'::jsonb) from users u left join json_store v on v.username=u.username and v.store_key=$2
		where u.username=$1`, username(input), taskConcurrencyKey).Scan(&account.UserID, &account.UserName, &digest, &salt, &taskConcurrency)
	if errors.Is(err, pgx.ErrNoRows) || (err == nil && !verifyPassword(input.Password, digest, salt)) {
		write(w, response{Code: 401, Message: "用户名或密码错误"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	if salt != "" {
		updated, hashErr := bcrypt.GenerateFromPassword([]byte(input.Password), bcrypt.DefaultCost)
		if hashErr != nil {
			serverError(w, hashErr)
			return
		}
		_, err = s.db.Exec(request.Context(), "update users set password_hash=$1,salt='' where id=$2 and password_hash=$3", string(updated), account.UserID, digest)
		if err != nil {
			serverError(w, err)
			return
		}
	}
	var entropy [32]byte
	if _, err := rand.Read(entropy[:]); err != nil {
		serverError(w, err)
		return
	}
	token := base64.RawURLEncoding.EncodeToString(entropy[:])
	if err := s.createLocalSession(request.Context(), account.UserID, tokenDigest(token), profile); err != nil {
		serverError(w, err)
		return
	}
	account.ExpireTime = s.readUserExpireTime(request.Context(), account.UserName)
	write(w, response{Code: 200, Message: "登录成功", Data: struct {
		localUser
		Session         string          `json:"session"`
		TaskConcurrency json.RawMessage `json:"taskConcurrency"`
	}{localUser: account, Session: token, TaskConcurrency: taskConcurrency}})
}

func (s *server) createLocalSession(ctx context.Context, owner int64, tokenHash []byte, profile string) error {
	const insertSession = `insert into local_sessions(token_hash,user_id,expires_at,desktop_profile_id)
		values($1,$2,now()+interval '12 hours',nullif($3,''))`
	if profile == "" {
		_, err := s.db.Exec(ctx, insertSession, tokenHash, owner, profile)
		return err
	}
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return err
	}
	defer tx.Rollback(ctx)
	if _, err := tx.Exec(ctx, `select id from users where id=$1 for no key update`, owner); err != nil {
		return err
	}
	var previousHash []byte
	err = tx.QueryRow(ctx, `delete from local_sessions where user_id=$1 and desktop_profile_id=$2
		returning token_hash`, owner, profile).Scan(&previousHash)
	if err != nil && !errors.Is(err, pgx.ErrNoRows) {
		return err
	}
	if len(previousHash) != 0 {
		if err := stopLiveLotteryMembers(ctx, tx, "user_id=$1 and manual_session_hash=$2", owner, previousHash); err != nil {
			return err
		}
	}
	if _, err := tx.Exec(ctx, insertSession, tokenHash, owner, profile); err != nil {
		return err
	}
	return tx.Commit(ctx)
}

func (s *server) userInfo(w http.ResponseWriter, request *http.Request) {
	account := currentUser(request)
	account.ExpireTime = s.readUserExpireTime(request.Context(), account.UserName)
	write(w, response{Code: 200, Data: account})
}

func (s *server) changePassword(w http.ResponseWriter, request *http.Request) {
	values := body(request)
	oldPassword, _ := values["oldPassword"].(string)
	newPassword, _ := values["newPassword"].(string)
	if len(oldPassword) == 0 || len(oldPassword) > 72 || len(newPassword) < 6 || len(newPassword) > 72 {
		write(w, response{Code: 400, Message: "旧密码不能为空，新密码须为 6–20 个字符"})
		return
	}
	account := currentUser(request)
	var digest, salt string
	err := s.db.QueryRow(request.Context(), `select password_hash,salt from users where id=$1`, account.UserID).Scan(&digest, &salt)
	if err != nil {
		serverError(w, err)
		return
	}
	if !verifyPassword(oldPassword, digest, salt) {
		write(w, response{Code: 401, Message: "旧密码错误"})
		return
	}
	updated, err := bcrypt.GenerateFromPassword([]byte(newPassword), bcrypt.DefaultCost)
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
	if _, err := tx.Exec(request.Context(), `update users set password_hash=$1,salt='' where id=$2`, string(updated), account.UserID); err != nil {
		serverError(w, err)
		return
	}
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
	write(w, response{Code: 200, Message: "密码修改成功，请使用新密码重新登录"})
}

func (s *server) logout(w http.ResponseWriter, request *http.Request) {
	ctx := request.Context()
	owner := currentUser(request).UserID
	sessionHash := tokenDigest(bearer(request))
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	if _, err := tx.Exec(ctx, "delete from local_sessions where token_hash=$1 and user_id=$2", sessionHash, owner); err != nil {
		serverError(w, err)
		return
	}
	if err := stopLiveLotteryMembers(ctx, tx, "user_id=$1 and manual_session_hash=$2", owner, sessionHash); err != nil {
		serverError(w, err)
		return
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200})
}
