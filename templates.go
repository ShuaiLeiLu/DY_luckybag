package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/egoist/mygo"
)

const templateFileLimit = 1 << 20

var templateFileFilters = []mygo.FileFilter{{Name: "JSON 模板备份", Extensions: []string{"json"}}}

func (workspace *Workspace) ImportTemplates(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "不支持的本地请求"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地账号"}
	}
	paths, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
		Parent: mygo.CallerWindow(ctx), Title: "导入模板备份", Filters: templateFileFilters,
	})
	if err != nil {
		return apiResponse{Code: 500, Message: "无法打开文件选择器"}
	}
	if len(paths) == 0 {
		return apiResponse{Code: 200, Data: json.RawMessage(`{"cancelled":true}`)}
	}
	info, err := os.Stat(paths[0])
	if err != nil || !info.Mode().IsRegular() || info.Size() == 0 || info.Size() > templateFileLimit {
		return apiResponse{Code: 400, Message: "请选择不超过 1 MiB 的 JSON 模板备份"}
	}
	file, err := os.Open(paths[0])
	if err != nil {
		return apiResponse{Code: 400, Message: "无法读取模板备份"}
	}
	defer file.Close()
	data, err := io.ReadAll(io.LimitReader(file, templateFileLimit+1))
	if err != nil || int64(len(data)) != info.Size() {
		return apiResponse{Code: 400, Message: "模板备份读取失败，或读取期间大小发生变化"}
	}
	return workspace.requestWithToken(ctx, http.MethodPost, "/api/templates/import", "application/json", bytes.NewReader(data), 10*time.Second, token)
}

func (workspace *Workspace) ExportTemplates(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "不支持的本地请求"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地账号"}
	}
	result := workspace.requestWithToken(ctx, http.MethodPost, "/api/templates/archive", "application/json", strings.NewReader("{}"), 5*time.Second, token)
	if result.Code != 200 {
		return result
	}
	if len(result.Data)+1 > templateFileLimit || !json.Valid(result.Data) {
		return apiResponse{Code: 502, Message: "模板备份格式不正确或超过 1 MiB"}
	}
	name, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
		Parent: mygo.CallerWindow(ctx), Title: "保存模板备份", DefaultPath: "本地任务模板.json", Filters: templateFileFilters,
	})
	if err != nil {
		return apiResponse{Code: 500, Message: "无法打开保存对话框"}
	}
	if name == "" {
		return apiResponse{Code: 200, Data: json.RawMessage(`{"cancelled":true}`)}
	}
	if !strings.EqualFold(filepath.Ext(name), ".json") {
		name += ".json"
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if ctx.Err() != nil || workspace.token != token {
		return apiResponse{Code: 409, Message: "本地会话已变更，请重试"}
	}
	file, err := os.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if errors.Is(err, os.ErrExist) {
		return apiResponse{Code: 409, Message: "已有同名文件，请换一个文件名"}
	}
	if err != nil {
		return apiResponse{Code: 500, Message: "无法创建模板备份文件"}
	}
	_, writeErr := file.Write(append(result.Data, '\n'))
	closeErr := file.Close()
	if errors.Join(writeErr, closeErr) != nil {
		return apiResponse{Code: 500, Message: "模板备份未完整写入，请检查磁盘后重试"}
	}
	return apiResponse{Code: 200, Data: json.RawMessage(`{"cancelled":false}`)}
}
