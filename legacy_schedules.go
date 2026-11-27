package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"time"

	"github.com/egoist/mygo"
)

func readLegacyScheduleConfig(file io.Reader) ([]byte, error) {
	reader := bufio.NewReader(file)
	if prefix, _ := reader.Peek(3); bytes.Equal(prefix, []byte("\xef\xbb\xbf")) {
		_, _ = reader.Discard(3)
	}
	var store *struct {
		Plans []json.RawMessage `json:"scheduled_tasks_v1,omitempty"`
		Runs  []json.RawMessage `json:"scheduled_task_runs_v1,omitempty"`
	}
	decoder := json.NewDecoder(reader)
	if err := decoder.Decode(&store); err != nil || store == nil || decoder.Decode(new(any)) != io.EOF {
		return nil, errors.New("无法读取旧版定时任务配置")
	}
	if len(store.Plans) == 0 && len(store.Runs) == 0 {
		return nil, nil
	}
	data, err := json.Marshal(store)
	if err != nil {
		return nil, errors.New("无法读取旧版定时任务配置")
	}
	if len(data) > templateFileLimit {
		return nil, errors.New("旧版计划和运行记录超过 1 MiB")
	}
	return data, nil
}

func (workspace *Workspace) ImportLegacyTaskSchedules(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "不支持的本地请求"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地账号"}
	}
	options := mygo.OpenDialogOptions{
		Parent: mygo.CallerWindow(ctx), Title: "选择旧版启航的 config.json",
		Filters: []mygo.FileFilter{{Name: "旧版 JSON 配置", Extensions: []string{"json"}}},
	}
	if profile, err := os.UserConfigDir(); err == nil {
		candidate := filepath.Join(profile, "qihang", "config.json")
		if info, err := os.Stat(candidate); err == nil && info.Mode().IsRegular() {
			options.DefaultPath = candidate
		}
	}
	paths, err := mygo.Dialog.Open(options)
	if err != nil {
		return apiResponse{Code: 500, Message: "无法打开文件选择器"}
	}
	if len(paths) != 1 {
		return apiResponse{Code: 200, Data: json.RawMessage(`{"cancelled":true}`)}
	}
	file, err := os.Open(paths[0])
	if err != nil {
		return apiResponse{Code: 400, Message: "无法打开旧版配置"}
	}
	defer file.Close()
	if info, err := file.Stat(); err != nil || !info.Mode().IsRegular() {
		return apiResponse{Code: 400, Message: "请选择旧版 JSON 配置文件"}
	}
	data, err := readLegacyScheduleConfig(file)
	if err != nil {
		return apiResponse{Code: 400, Message: err.Error()}
	}
	if len(data) == 0 {
		return apiResponse{Code: 200, Data: json.RawMessage(`{"empty":true}`)}
	}
	workspace.mu.Lock()
	current := workspace.token == token
	workspace.mu.Unlock()
	if !current || ctx.Err() != nil {
		return apiResponse{Code: 409, Message: "本地会话已变更，请重试"}
	}
	return workspace.requestWithToken(ctx, http.MethodPost, "/api/taskSchedules/importLegacy", "application/json", bytes.NewReader(data), 10*time.Second, token)
}
