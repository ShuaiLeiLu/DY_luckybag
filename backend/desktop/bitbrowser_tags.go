package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"log"
	"net/http"
	"strings"
	"time"
)

const bitBrowserExceptionTagColor = "#E60E0E"

var bitBrowserExceptionTagNames = map[string]string{
	"captcha":             "滑块验证",
	"muted":               "账号禁言",
	"offline":             "账号掉线",
	"missingLottery":      "看不到福袋",
	"insufficientBalance": "余额不足",
}

var bitBrowserExceptionTagSettings = map[string]string{
	"captcha":             "tagOnCaptcha",
	"muted":               "tagOnMutedAccount",
	"offline":             "tagOnOffline",
	"missingLottery":      "tagOnMissingLottery",
	"insufficientBalance": "tagOnInsufficientBalance",
}

type bitBrowserTag struct {
	ID       string `json:"id"`
	TagName  string `json:"tagName"`
	TagColor string `json:"tagColor"`
}

func (manager *bitBrowserManager) listTags(ctx context.Context) ([]bitBrowserTag, error) {
	env, err := manager.post(ctx, "/browserTag/list", map[string]any{}, bitBrowserCallTimeout)
	if err != nil {
		return nil, err
	}
	var direct []bitBrowserTag
	if json.Unmarshal(env.Data, &direct) == nil {
		return direct, nil
	}
	var wrapped struct {
		List []bitBrowserTag `json:"list"`
	}
	if json.Unmarshal(env.Data, &wrapped) == nil {
		return wrapped.List, nil
	}
	return nil, errors.New("比特浏览器标签列表格式无效")
}

func (manager *bitBrowserManager) createTag(ctx context.Context, name, color string) (bitBrowserTag, error) {
	if color == "" {
		color = bitBrowserExceptionTagColor
	}
	env, err := manager.post(ctx, "/browserTag/create", map[string]any{
		"tagName":  name,
		"tagColor": color,
	}, bitBrowserCallTimeout)
	if err != nil {
		return bitBrowserTag{}, err
	}
	var created bitBrowserTag
	if json.Unmarshal(env.Data, &created) == nil && strings.TrimSpace(created.ID) != "" {
		return created, nil
	}
	var idOnly string
	if json.Unmarshal(env.Data, &idOnly) == nil && strings.TrimSpace(idOnly) != "" {
		return bitBrowserTag{ID: strings.TrimSpace(idOnly), TagName: name, TagColor: color}, nil
	}
	tags, listErr := manager.listTags(ctx)
	if listErr == nil {
		for _, tag := range tags {
			if strings.TrimSpace(tag.TagName) == name && strings.TrimSpace(tag.ID) != "" {
				return tag, nil
			}
		}
	}
	return bitBrowserTag{}, errors.New("创建比特浏览器标签后未获取到标签编号")
}

func (manager *bitBrowserManager) ensureTag(ctx context.Context, name, color string) (string, error) {
	tags, err := manager.listTags(ctx)
	if err != nil {
		return "", err
	}
	for _, tag := range tags {
		if strings.TrimSpace(tag.TagName) == name && strings.TrimSpace(tag.ID) != "" {
			return strings.TrimSpace(tag.ID), nil
		}
	}
	created, err := manager.createTag(ctx, name, color)
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(created.ID), nil
}

func (manager *bitBrowserManager) bindTagToWindow(ctx context.Context, bitID, tagID string) error {
	_, err := manager.post(ctx, "/browserTag/updateRelation", map[string]any{
		"browserId":    bitID,
		"addTagIds":    []string{tagID},
		"removeTagIds": []string{},
	}, bitBrowserCallTimeout)
	return err
}

func (manager *bitBrowserManager) tagExceptionWindow(ctx context.Context, bitID, tagKey string) error {
	name := bitBrowserExceptionTagNames[tagKey]
	if name == "" || strings.TrimSpace(bitID) == "" {
		return nil
	}
	tagID, err := manager.ensureTag(ctx, name, bitBrowserExceptionTagColor)
	if err != nil || tagID == "" {
		return err
	}
	return manager.bindTagToWindow(ctx, strings.TrimSpace(bitID), tagID)
}

func (manager *bitBrowserManager) clearAllExceptionTags(ctx context.Context) (int, error) {
	tags, err := manager.listTags(ctx)
	if err != nil {
		return 0, err
	}
	knownNames := make(map[string]bool, len(bitBrowserExceptionTagNames))
	for _, name := range bitBrowserExceptionTagNames {
		knownNames[name] = true
	}
	var ids []string
	for _, tag := range tags {
		if knownNames[strings.TrimSpace(tag.TagName)] && strings.TrimSpace(tag.ID) != "" {
			ids = append(ids, strings.TrimSpace(tag.ID))
		}
	}
	if len(ids) == 0 {
		return 0, nil
	}
	if _, err := manager.post(ctx, "/browserTag/delete", map[string]any{"ids": ids}, bitBrowserCallTimeout); err != nil {
		return 0, err
	}
	return len(ids), nil
}

func (workspace *Workspace) ClearExceptionTags(ctx context.Context) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台删除异常标签"}
	}
	token := workspace.sessionToken()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地工作台"}
	}
	localReply := workspace.requestWithToken(ctx, "POST", "/api/browser/clearExceptionTags", "application/json", bytes.NewReader([]byte("{}")), 5*time.Second, token)
	if localReply.Code != http.StatusOK {
		return localReply
	}
	removed := 0
	manager := workspace.ensureBitBrowserManager()
	if _, _, ok := manager.endpoint(); !ok {
		manager.probe(ctx, workspace.loadSavedBitBrowserConfig(ctx, token))
	}
	if _, _, ok := manager.endpoint(); ok {
		if count, err := manager.clearAllExceptionTags(ctx); err != nil {
			log.Printf("clear bitbrowser exception tags: %v", err)
		} else {
			removed = count
		}
	}
	data, _ := json.Marshal(map[string]any{"implemented": true, "removed": removed})
	return apiResponse{Code: 200, Data: data}
}

func (workspace *Workspace) tagBitBrowserExceptionBestEffort(ctx context.Context, token string, windowID int64, tagKey string) {
	settingField := bitBrowserExceptionTagSettings[tagKey]
	if settingField == "" || windowID <= 0 || token == "" {
		return
	}
	workspace.browsers.mu.Lock()
	meta := workspace.browsers.bitWindows[windowID]
	workspace.browsers.mu.Unlock()
	if meta.ExternalID == "" {
		return
	}
	manager := workspace.ensureBitBrowserManager()
	if _, _, ok := manager.endpoint(); !ok {
		return
	}
	diagReply := workspace.requestWithToken(ctx, "POST", "/api/diagnostics/get", "application/json", bytes.NewReader([]byte("{}")), 3*time.Second, token)
	if diagReply.Code == http.StatusOK && len(diagReply.Data) > 0 {
		var settings map[string]any
		if json.Unmarshal(diagReply.Data, &settings) == nil {
			if enabled, ok := settings[settingField].(bool); ok && !enabled {
				return
			}
		}
	}
	tagCtx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
	defer cancel()
	if err := manager.tagExceptionWindow(tagCtx, meta.ExternalID, tagKey); err != nil {
		log.Printf("tag bitbrowser window %s (%s): %v", meta.ExternalID, tagKey, err)
	}
}
