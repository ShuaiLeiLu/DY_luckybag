package main

import (
	"context"
	"encoding/json"
	"errors"
	"regexp"
)

var rememberedLoginName = regexp.MustCompile(`^[A-Za-z0-9]{6,20}$`)
var errRememberedPassword = errors.New("remembered login password unavailable")

func rememberLoginReply(reply apiResponse, request []byte) apiResponse {
	if reply.Code != 200 {
		return reply
	}
	var form struct {
		Password         string `json:"password"`
		RememberPassword bool   `json:"rememberPassword"`
	}
	if json.Unmarshal(request, &form) != nil || !form.RememberPassword || len(form.Password) == 0 || len(form.Password) > 72 {
		return reply
	}
	var account struct {
		UserName          string `json:"userName"`
		ExpireTime        int64  `json:"expireTime,omitempty"`
		ProtectedPassword string `json:"protectedPassword,omitempty"`
	}
	if json.Unmarshal(reply.Data, &account) != nil || !rememberedLoginName.MatchString(account.UserName) {
		return reply
	}
	protected, err := protectRememberedPassword(account.UserName, form.Password)
	if err == nil {
		account.ProtectedPassword = protected
		reply.Data, _ = json.Marshal(account)
	}
	return reply
}

func (workspace *Workspace) restoreRememberedPassword(ctx context.Context, user, protected string) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地登录页读取记忆密码"}
	}
	if !rememberedLoginName.MatchString(user) || protected == "" || len(protected) > 4096 {
		return apiResponse{Code: 400, Message: "记住的登录信息无效"}
	}
	password, err := unprotectRememberedPassword(user, protected)
	if err != nil {
		return apiResponse{Code: 422, Message: "无法恢复记住的密码"}
	}
	data, _ := json.Marshal(password)
	return apiResponse{Code: 200, Data: data}
}
