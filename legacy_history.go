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
	"time"

	"github.com/egoist/mygo"
)

const maxBackupBytes = 16 << 20

var errLegacyHistoryFile = errors.New("请选择不超过 16 MiB 的 SQLite 文件。")
var errLegacyHistoryJournal = errors.New("旧库使用 WAL 或存在事务日志。请先关闭旧版启航，再用 SQLite 生成独立的单文件备份。")
var errLegacyHistoryChanged = errors.New("数据库读取失败或读取期间发生变化。请关闭旧版启航，或导入独立备份。")

func legacyHistoryPath(home string) string {
	return filepath.Join(home, ".qihang", "data", "db", "data.db")
}

func checkLegacyHistorySidecars(root *os.Root, name string) error {
	for _, suffix := range []string{"-wal", "-shm", "-journal"} {
		if _, err := root.Lstat(name + suffix); err == nil {
			return errLegacyHistoryJournal
		} else if !errors.Is(err, os.ErrNotExist) {
			return errLegacyHistoryChanged
		}
	}
	return nil
}

func readLegacyHistoryFile(path string) ([]byte, error) {
	directory, name := filepath.Split(path)
	if name == "" || !filepath.IsAbs(path) {
		return nil, errLegacyHistoryFile
	}
	root, err := os.OpenRoot(directory)
	if err != nil {
		return nil, err
	}
	defer root.Close()
	initial, err := root.Lstat(name)
	if err != nil {
		return nil, err
	}
	if !initial.Mode().IsRegular() || initial.Size() < 100 || initial.Size() > maxBackupBytes {
		return nil, errLegacyHistoryFile
	}
	if err := checkLegacyHistorySidecars(root, name); err != nil {
		return nil, err
	}
	file, err := root.Open(name)
	if err != nil {
		return nil, errLegacyHistoryChanged
	}
	defer file.Close()
	opened, err := file.Stat()
	if err != nil || !sameHistoryFile(initial, opened) {
		return nil, errLegacyHistoryChanged
	}
	data, err := io.ReadAll(io.LimitReader(file, initial.Size()+1))
	if err != nil || int64(len(data)) != initial.Size() {
		return nil, errLegacyHistoryChanged
	}
	final, err := root.Lstat(name)
	if err != nil || !sameHistoryFile(initial, final) {
		return nil, errLegacyHistoryChanged
	}
	if err := checkLegacyHistorySidecars(root, name); err != nil {
		return nil, err
	}
	if !bytes.HasPrefix(data, []byte("SQLite format 3\x00")) {
		return nil, errLegacyHistoryFile
	}
	if data[18] == 2 || data[19] == 2 {
		return nil, errLegacyHistoryJournal
	}
	if data[18] != 1 || data[19] != 1 {
		return nil, errLegacyHistoryFile
	}
	return data, nil
}

func sameHistoryFile(initial, current os.FileInfo) bool {
	return current.Mode().IsRegular() && os.SameFile(initial, current) &&
		initial.Size() == current.Size() && initial.ModTime().Equal(current.ModTime())
}

func (workspace *Workspace) ImportSQLite(ctx context.Context, useDefaultLocation bool) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "不支持的本地请求"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地账号"}
	}
	var path string
	if useDefaultLocation {
		home, err := os.UserHomeDir()
		if err != nil {
			return apiResponse{Code: 400, Message: "无法定位本机旧库，请选择独立备份。"}
		}
		path = legacyHistoryPath(home)
	} else {
		paths, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
			Parent: mygo.CallerWindow(ctx), Title: "选择旧版 SQLite 备份", ButtonLabel: "迁移到当前账号",
			Filters: []mygo.FileFilter{{Name: "SQLite 备份", Extensions: []string{"db", "sqlite", "sqlite3"}}},
		})
		if err != nil {
			return apiResponse{Code: 500, Message: "无法打开文件选择器"}
		}
		if len(paths) != 1 {
			return apiResponse{Code: 200, Data: json.RawMessage(`{"cancelled":true}`)}
		}
		path = paths[0]
	}
	data, err := readLegacyHistoryFile(path)
	switch {
	case errors.Is(err, os.ErrNotExist) && useDefaultLocation:
		return apiResponse{Code: 404, Message: "未找到本机旧版启航历史库，请选择独立备份。"}
	case errors.Is(err, errLegacyHistoryJournal):
		return apiResponse{Code: 422, Message: errLegacyHistoryJournal.Error()}
	case errors.Is(err, errLegacyHistoryFile):
		return apiResponse{Code: 400, Message: errLegacyHistoryFile.Error()}
	case err != nil:
		return apiResponse{Code: 400, Message: errLegacyHistoryChanged.Error()}
	}
	return workspace.requestWithToken(ctx, http.MethodPost, "/api/history/importSQLite", "application/vnd.sqlite3", bytes.NewReader(data), 30*time.Second, token)
}
