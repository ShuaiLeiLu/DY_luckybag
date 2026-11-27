package main

import (
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"io"
	"io/fs"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"time"
	"unicode/utf16"
	"unicode/utf8"

	"github.com/egoist/mygo"
	"github.com/syndtr/goleveldb/leveldb"
	"github.com/syndtr/goleveldb/leveldb/opt"
	"github.com/syndtr/goleveldb/leveldb/storage"
)

const legacyStoreLimit = 32 << 20
const legacyStoreFileLimit = 512
const legacyTemplateStorageKey = "_file://\x00\x01douyin_lottery_task_templates"

var legacyManifestPattern = regexp.MustCompile(`^MANIFEST-([0-9]{6,12})$`)
var legacyDataPattern = regexp.MustCompile(`^([0-9]{6,12})\.(log|ldb|sst)$`)
var errLegacyStore = errors.New("无法读取完整的旧版模板库。请先退出旧版软件，再选择其数据目录。")
var errLegacyStoreSize = errors.New("旧版模板库超过 32 MiB 或文件数超过上限。")
var errLegacyTemplate = errors.New("旧版模板不是可导入的 JSON 数组，或数据超出 1 MiB。")

func openLegacyTemplateRoot(selection string) (*os.Root, error) {
	if !filepath.IsAbs(selection) || strings.HasPrefix(selection, `\\`) {
		return nil, errLegacyStore
	}
	resolved, err := filepath.EvalSymlinks(selection)
	if err != nil || !filepath.IsAbs(resolved) || strings.HasPrefix(resolved, `\\`) {
		return nil, errLegacyStore
	}
	root, err := os.OpenRoot(resolved)
	if err != nil {
		return nil, errLegacyStore
	}
	return root, nil
}

func openLegacyTemplateLevelDB(root *os.Root) (*os.Root, error) {
	directory := filepath.Join("Local Storage", "leveldb")
	for _, name := range []string{"Local Storage", directory} {
		info, err := root.Lstat(name)
		if err != nil || !info.IsDir() {
			if errors.Is(err, fs.ErrNotExist) {
				return nil, nil
			}
			return nil, errLegacyStore
		}
	}
	return root.OpenRoot(directory)
}

func legacyStoreFile(root *os.Root, name string, limit int64) ([]byte, error) {
	info, err := root.Lstat(name)
	if err != nil || !info.Mode().IsRegular() {
		return nil, errLegacyStore
	}
	if info.Size() > limit {
		return nil, errLegacyStoreSize
	}
	file, err := root.Open(name)
	if err != nil {
		return nil, errLegacyStore
	}
	defer file.Close()
	opened, err := file.Stat()
	if err != nil || !os.SameFile(info, opened) || !opened.ModTime().Equal(info.ModTime()) || opened.Size() != info.Size() {
		return nil, errLegacyStore
	}
	data, err := io.ReadAll(io.LimitReader(file, info.Size()+1))
	if err != nil || int64(len(data)) != info.Size() {
		return nil, errLegacyStore
	}
	return data, nil
}

func legacyStoreInventory(root *os.Root, manifest string) (map[string]fs.FileInfo, error) {
	dir, err := root.Open(".")
	if err != nil {
		return nil, errLegacyStore
	}
	defer dir.Close()
	entries, err := dir.ReadDir(legacyStoreFileLimit + 1)
	if err != nil && !errors.Is(err, io.EOF) {
		return nil, errLegacyStore
	}
	if len(entries) > legacyStoreFileLimit {
		return nil, errLegacyStoreSize
	}
	files := make(map[string]fs.FileInfo)
	var total int64
	for _, entry := range entries {
		name := entry.Name()
		if name != manifest && !legacyDataPattern.MatchString(name) {
			continue
		}
		info, err := root.Lstat(name)
		if err != nil || !info.Mode().IsRegular() {
			return nil, errLegacyStore
		}
		if info.Size() > legacyStoreLimit-total {
			return nil, errLegacyStoreSize
		}
		total += info.Size()
		files[name] = info
	}
	if _, found := files[manifest]; !found {
		return nil, errLegacyStore
	}
	return files, nil
}

func copyLegacyStore(ctx context.Context, root *os.Root, snapshot storage.Storage) error {
	current, err := legacyStoreFile(root, "CURRENT", 64)
	if err != nil {
		return errLegacyStore
	}
	manifest := strings.TrimSpace(string(current))
	match := legacyManifestPattern.FindStringSubmatch(manifest)
	if match == nil {
		return errLegacyStore
	}
	manifestNumber, err := strconv.ParseInt(match[1], 10, 64)
	if err != nil {
		return errLegacyStore
	}
	meta := storage.FileDesc{Type: storage.TypeManifest, Num: manifestNumber}
	before, err := legacyStoreInventory(root, manifest)
	if err != nil {
		return err
	}
	seen := make(map[storage.FileDesc]bool)
	var stored int64
	for name, info := range before {
		if err := ctx.Err(); err != nil {
			return err
		}
		file := meta
		if name != manifest {
			parts := legacyDataPattern.FindStringSubmatch(name)
			file.Num, err = strconv.ParseInt(parts[1], 10, 64)
			if err != nil {
				return errLegacyStore
			}
			file.Type = storage.TypeTable
			if parts[2] == "log" {
				file.Type = storage.TypeJournal
			}
		}
		if seen[file] {
			return errLegacyStore
		}
		seen[file] = true
		data, err := legacyStoreFile(root, name, legacyStoreLimit-stored)
		if err != nil || int64(len(data)) != info.Size() {
			return errLegacyStore
		}
		stored += int64(len(data))
		writer, err := snapshot.Create(file)
		if err != nil {
			return errLegacyStore
		}
		_, writeErr := writer.Write(data)
		if errors.Join(writeErr, writer.Close()) != nil {
			return errLegacyStore
		}
	}
	after, err := legacyStoreInventory(root, manifest)
	if err != nil || len(before) != len(after) {
		return errLegacyStore
	}
	for name, info := range before {
		stat, exists := after[name]
		if !exists || !os.SameFile(info, stat) || info.Size() != stat.Size() || !info.ModTime().Equal(stat.ModTime()) {
			return errLegacyStore
		}
	}
	verified, err := legacyStoreFile(root, "CURRENT", 64)
	if err != nil || !bytes.Equal(current, verified) || snapshot.SetMeta(meta) != nil {
		return errLegacyStore
	}
	return nil
}

func decodeLegacyTemplateStorage(raw []byte) ([]byte, error) {
	if len(raw) == 0 || len(raw) > 2*templateFileLimit+1 {
		return nil, errLegacyTemplate
	}
	var decoded []byte
	switch raw[0] {
	case 0:
		if len(raw)%2 != 1 {
			return nil, errLegacyTemplate
		}
		units := make([]uint16, len(raw)/2)
		for index := range units {
			units[index] = binary.LittleEndian.Uint16(raw[1+index*2:])
		}
		decoded = []byte(string(utf16.Decode(units)))
	case 1:
		decoded = make([]byte, 0, len(raw)-1)
		for _, character := range raw[1:] {
			decoded = utf8.AppendRune(decoded, rune(character))
		}
	default:
		return nil, errLegacyTemplate
	}
	decoded = bytes.TrimSpace(decoded)
	if len(decoded) == 0 || len(decoded) > templateFileLimit || decoded[0] != '[' || !json.Valid(decoded) {
		return nil, errLegacyTemplate
	}
	if len(bytes.TrimSpace(decoded[1:len(decoded)-1])) == 0 {
		return nil, nil
	}
	return decoded, nil
}

func readLegacyTemplateDirectory(ctx context.Context, selection string) ([]byte, error) {
	root, err := openLegacyTemplateRoot(selection)
	if err != nil {
		return nil, errLegacyStore
	}
	defer root.Close()
	if current, err := root.Lstat("CURRENT"); err == nil && current.Mode().IsRegular() {
		return readLegacyTemplateLevelDB(ctx, root)
	}
	records, configErr := readLegacyTemplateConfig(root)
	if len(records) != 0 {
		return records, nil
	}
	levelDB, err := openLegacyTemplateLevelDB(root)
	if err != nil {
		return nil, err
	}
	if levelDB == nil {
		if _, err := root.Lstat("config.json"); errors.Is(err, fs.ErrNotExist) {
			return nil, errLegacyStore
		}
		return nil, configErr
	}
	defer levelDB.Close()
	records, err = readLegacyTemplateLevelDB(ctx, levelDB)
	if err != nil || len(records) != 0 {
		return records, err
	}
	return nil, configErr
}

func readLegacyTemplateConfig(root *os.Root) ([]byte, error) {
	if _, err := root.Lstat("config.json"); errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	} else if err != nil {
		return nil, errLegacyStore
	}
	data, err := legacyStoreFile(root, "config.json", legacyStoreLimit)
	if err != nil {
		return nil, err
	}
	var config struct {
		Templates json.RawMessage `json:"douyin_lottery_task_templates"`
		Previous  json.RawMessage `json:"douyin_lottery_config"`
	}
	if json.Unmarshal(bytes.TrimPrefix(data, []byte("\xef\xbb\xbf")), &config) != nil {
		return nil, errors.New("无法读取旧版 config.json 中的模板")
	}
	var templates []json.RawMessage
	if json.Unmarshal(config.Templates, &templates) == nil && len(templates) != 0 {
		if len(config.Templates) > templateFileLimit {
			return nil, errLegacyTemplate
		}
		return config.Templates, nil
	}
	previous := bytes.TrimSpace(config.Previous)
	if len(previous) == 0 || bytes.Equal(previous, []byte("null")) {
		return nil, nil
	}
	if previous[0] != '{' || len(previous) > templateFileLimit {
		return nil, errLegacyTemplate
	}
	archive, err := json.Marshal([]struct {
		Name   string          `json:"name"`
		Config json.RawMessage `json:"config"`
	}{{Name: "原有配置", Config: previous}})
	if err != nil || len(archive) > templateFileLimit {
		return nil, errLegacyTemplate
	}
	return archive, nil
}

func readLegacyTemplateLevelDB(ctx context.Context, root *os.Root) ([]byte, error) {
	snapshot := storage.NewMemStorage()
	defer snapshot.Close()
	if err := copyLegacyStore(ctx, root, snapshot); err != nil {
		return nil, err
	}
	db, err := leveldb.Open(snapshot, &opt.Options{ReadOnly: true, ErrorIfMissing: true, Strict: opt.StrictAll})
	if err != nil {
		return nil, errLegacyStore
	}
	defer db.Close()
	value, err := db.Get([]byte(legacyTemplateStorageKey), nil)
	if errors.Is(err, leveldb.ErrNotFound) {
		return nil, nil
	}
	if err != nil {
		return nil, errLegacyStore
	}
	return decodeLegacyTemplateStorage(value)
}

func (workspace *Workspace) ImportLegacyTemplateDirectory(ctx context.Context) apiResponse {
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
		Parent: mygo.CallerWindow(ctx), Title: "选择已退出的旧版启航数据目录", Directory: true,
		ButtonLabel: "迁移模板到当前账号",
	}
	if profile, err := os.UserConfigDir(); err == nil {
		candidate := filepath.Join(profile, "qihang")
		if info, err := os.Stat(candidate); err == nil && info.IsDir() {
			options.DefaultPath = candidate
		}
	}
	paths, err := mygo.Dialog.Open(options)
	if err != nil {
		return apiResponse{Code: 500, Message: "无法打开目录选择器"}
	}
	if len(paths) != 1 {
		return apiResponse{Code: 200, Data: json.RawMessage(`{"cancelled":true}`)}
	}
	data, err := readLegacyTemplateDirectory(ctx, paths[0])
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
	return workspace.requestWithToken(ctx, http.MethodPost, "/api/templates/import", "application/json", bytes.NewReader(data), 10*time.Second, token)
}
