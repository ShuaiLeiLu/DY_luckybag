package main

import (
	"bytes"
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"log"
	"math"
	"net/http"
	"slices"
	"strconv"
	"strings"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const windowArrangementDelay = 1500 * time.Millisecond

type windowArrangement struct {
	enabled, descending         bool
	x, y, width, height         int
	columns, spacingX, spacingY int
	offsetX, offsetY            int
}

func readWindowArrangement(data json.RawMessage) windowArrangement {
	var settings struct {
		Enabled any            `json:"windowAutoArrangeEnabled"`
		Bounds  map[string]any `json:"windowBoundsConfig"`
	}
	_ = json.Unmarshal(data, &settings)
	enabled := false
	switch value := settings.Enabled.(type) {
	case bool:
		enabled = value
	case float64:
		enabled = value != 0
	case string:
		enabled = value != ""
	case []any, map[string]any:
		enabled = true
	}
	read := func(key string, fallback, minimum, maximum int) int {
		value, present := settings.Bounds[key]
		if !present {
			return fallback
		}
		var number float64
		switch value := value.(type) {
		case float64:
			number = value
		case string:
			value = strings.TrimSpace(value)
			if value != "" {
				parsed, err := strconv.ParseFloat(value, 64)
				if err != nil || math.IsNaN(parsed) || math.IsInf(parsed, 0) {
					return fallback
				}
				number = parsed
			}
		case bool:
			if value {
				number = 1
			}
		case nil:
		default:
			return fallback
		}
		return int(min(float64(maximum), max(float64(minimum), math.Round(number))))
	}
	return windowArrangement{
		enabled: enabled, descending: settings.Bounds["orderBy"] == "desc",
		x: read("startX", 0, 0, 10000), y: read("startY", 0, 0, 10000),
		width: read("width", 431, 100, 5000), height: read("height", 378, 100, 5000),
		columns: read("col", 5, 1, 200), spacingX: read("spaceX", 5, 0, 1000), spacingY: read("spaceY", 5, 0, 1000),
		offsetX: read("offsetX", 20, 0, 200), offsetY: read("offsetY", 20, 0, 200),
	}
}

type windowArrangementInput struct {
	Mode     string   `json:"mode"`
	IDs      []int64  `json:"ids"`
	StartX   *float64 `json:"startX"`
	StartY   *float64 `json:"startY"`
	Width    *float64 `json:"width"`
	Height   *float64 `json:"height"`
	Columns  *float64 `json:"col"`
	SpacingX *float64 `json:"spaceX"`
	SpacingY *float64 `json:"spaceY"`
	OffsetX  *float64 `json:"offsetX"`
	OffsetY  *float64 `json:"offsetY"`
	OrderBy  string   `json:"orderBy"`
}

func arrangementNumber(value float64, fallback, minimum, maximum int) int {
	if math.IsNaN(value) || math.IsInf(value, 0) {
		return fallback
	}
	return int(min(float64(maximum), max(float64(minimum), math.Round(value))))
}

func optionalArrangementNumber(value *float64, fallback, minimum, maximum int) int {
	if value == nil {
		return fallback
	}
	return arrangementNumber(*value, fallback, minimum, maximum)
}

func (input windowArrangementInput) arrangement() windowArrangement {
	return windowArrangement{
		descending: strings.EqualFold(strings.TrimSpace(input.OrderBy), "desc"),
		x:          optionalArrangementNumber(input.StartX, 0, 0, 10000),
		y:          optionalArrangementNumber(input.StartY, 0, 0, 10000),
		width:      optionalArrangementNumber(input.Width, 431, 100, 5000),
		height:     optionalArrangementNumber(input.Height, 378, 100, 5000),
		columns:    optionalArrangementNumber(input.Columns, 5, 1, 200),
		spacingX:   optionalArrangementNumber(input.SpacingX, 5, 0, 1000),
		spacingY:   optionalArrangementNumber(input.SpacingY, 5, 0, 1000),
		offsetX:    optionalArrangementNumber(input.OffsetX, 20, 0, 200),
		offsetY:    optionalArrangementNumber(input.OffsetY, 20, 0, 200),
	}
}

func (workspace *Workspace) ArrangeAccountWindows(ctx context.Context, input windowArrangementInput) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "只允许从本地工作台排列窗口"}
	}
	mode := strings.ToLower(strings.TrimSpace(input.Mode))
	if mode != "box" && mode != "diagonal" && mode != "flexable" {
		return apiResponse{Code: 400, Message: "不支持的窗口排列方式"}
	}
	arr := input.arrangement()
	bitIDs, seqs := workspace.browsers.bitBrowserArrangementTargets(input.IDs, arr.descending)
	if len(bitIDs) == 0 && len(input.IDs) > 0 {
		if token := workspace.sessionToken(); token != "" {
			if reply := workspace.requestWithToken(ctx, "POST", "/api/manager/getGroupList", "application/json", bytes.NewReader([]byte("{}")), 5*time.Second, token); reply.Code == http.StatusOK {
				workspace.cacheBrowserWindowMeta(reply.Data)
				bitIDs, seqs = workspace.browsers.bitBrowserArrangementTargets(input.IDs, arr.descending)
			}
		}
	}
	if len(bitIDs) > 0 {
		manager := workspace.ensureBitBrowserManager()
		if _, _, ok := manager.endpoint(); !ok {
			if token := workspace.sessionToken(); token != "" {
				manager.probe(ctx, workspace.loadSavedBitBrowserConfig(ctx, token))
			}
		}
		if _, _, ok := manager.endpoint(); ok {
			if err := manager.arrangeWindows(ctx, mode, arr, bitIDs, seqs); err != nil {
				log.Printf("bitbrowser arrange account windows (%s): %v", mode, err)
				return apiResponse{Code: 502, Message: "比特浏览器窗口排列失败：" + err.Error()}
			}
			data, _ := json.Marshal(map[string]any{"mode": mode, "arranged": len(bitIDs), "provider": "bitbrowser"})
			return apiResponse{Code: 200, Data: data}
		}
	}
	arranged := workspace.browsers.applyWindowArrangement(mode, arr, input.IDs)
	data, _ := json.Marshal(map[string]any{"mode": mode, "arranged": arranged})
	return apiResponse{Code: 200, Data: data}
}

func (browsers *workspaceBrowsers) bitBrowserArrangementTargets(selectedIDs []int64, descending bool) ([]string, []int) {
	browsers.mu.Lock()
	defer browsers.mu.Unlock()
	if len(browsers.bitWindows) == 0 {
		return nil, nil
	}
	type item struct {
		id         int64
		externalID string
		seq        int
	}
	var list []item
	if len(selectedIDs) > 0 {
		seen := make(map[int64]bool, len(selectedIDs))
		for _, id := range selectedIDs {
			if seen[id] {
				continue
			}
			seen[id] = true
			if meta, ok := browsers.bitWindows[id]; ok && meta.ExternalID != "" {
				list = append(list, item{id: id, externalID: meta.ExternalID, seq: meta.Seq})
			}
		}
	} else {
		for dir, id := range browsers.accountWindowIDs {
			profile := browsers.profiles[dir]
			if profile == nil || profile.browser == nil || profile.browser.closed.Load() {
				continue
			}
			if meta, ok := browsers.bitWindows[id]; ok && meta.ExternalID != "" {
				list = append(list, item{id: id, externalID: meta.ExternalID, seq: meta.Seq})
			}
		}
	}
	if len(list) == 0 {
		return nil, nil
	}
	slices.SortFunc(list, func(a, b item) int {
		if a.seq != b.seq && a.seq > 0 && b.seq > 0 {
			if descending {
				return cmp.Compare(b.seq, a.seq)
			}
			return cmp.Compare(a.seq, b.seq)
		}
		if descending {
			return cmp.Compare(b.id, a.id)
		}
		return cmp.Compare(a.id, b.id)
	})
	ids := make([]string, 0, len(list))
	seqs := make([]int, 0, len(list))
	for _, entry := range list {
		ids = append(ids, entry.externalID)
		if entry.seq > 0 {
			seqs = append(seqs, entry.seq)
		}
	}
	return ids, seqs
}

func (browsers *workspaceBrowsers) setWindowArrangement(arrangement windowArrangement, reset bool) {
	browsers.mu.Lock()
	defer browsers.mu.Unlock()
	if reset {
		browsers.accountWindowIDs = nil
	} else if browsers.windowArrangement == arrangement {
		return
	}
	browsers.windowArrangement = arrangement
	browsers.scheduleWindowArrangementLocked()
}

func (browsers *workspaceBrowsers) rememberAccountWindow(directory string, id int64) {
	browsers.mu.Lock()
	defer browsers.mu.Unlock()
	if browsers.accountWindowIDs[directory] == id {
		return
	}
	if browsers.accountWindowIDs == nil {
		browsers.accountWindowIDs = make(map[string]int64)
	}
	browsers.accountWindowIDs[directory] = id
	if browsers.profiles[directory] != nil {
		browsers.scheduleWindowArrangementLocked()
	}
}

func (browsers *workspaceBrowsers) accountWindowChanged(directory string) {
	browsers.mu.Lock()
	defer browsers.mu.Unlock()
	if browsers.accountWindowIDs[directory] != 0 {
		browsers.scheduleWindowArrangementLocked()
	}
}

func (browsers *workspaceBrowsers) scheduleWindowArrangementLocked() {
	if browsers.arrangementTimer != nil {
		browsers.arrangementTimer.Stop()
		browsers.arrangementTimer = nil
	}
	browsers.arrangementRevision++
	if browsers.windowArrangement.enabled {
		revision := browsers.arrangementRevision
		browsers.arrangementTimer = time.AfterFunc(windowArrangementDelay, func() {
			browsers.arrangeAccountWindows(revision)
		})
	}
}

func (browsers *workspaceBrowsers) arrangeAccountWindows(revision uint64) {
	browsers.mu.Lock()
	arrangement := browsers.windowArrangement
	bitAPI := browsers.bitAPI
	browsers.mu.Unlock()
	if bitAPI != nil {
		if _, _, ok := bitAPI.endpoint(); ok {
			if bitIDs, seqs := browsers.bitBrowserArrangementTargets(nil, arrangement.descending); len(bitIDs) > 0 {
				if err := bitAPI.arrangeWindows(context.Background(), "box", arrangement, bitIDs, seqs); err != nil {
					log.Printf("auto arrange bitbrowser windows: %v", err)
				}
				return
			}
		}
	}
	browsers.arrangeWindows("box", arrangement, nil, revision, true, false)
}

func (browsers *workspaceBrowsers) applyWindowArrangement(mode string, arrangement windowArrangement, ids []int64) int {
	return browsers.arrangeWindows(mode, arrangement, ids, 0, false, true)
}

func (browsers *workspaceBrowsers) arrangeWindows(mode string, arrangement windowArrangement, selectedIDs []int64, revision uint64, automatic, restrict bool) int {
	browsers.arrangementMu.Lock()
	defer browsers.arrangementMu.Unlock()
	browsers.lifetime.RLock()
	defer browsers.lifetime.RUnlock()
	browsers.mu.Lock()
	if browsers.stopped || automatic && browsers.arrangementRevision != revision {
		browsers.mu.Unlock()
		return 0
	}
	type target struct {
		id      int64
		profile *browserProfile
	}
	selected := make(map[int64]struct{}, len(selectedIDs))
	for _, id := range selectedIDs {
		selected[id] = struct{}{}
	}
	var targets []target
	for directory, id := range browsers.accountWindowIDs {
		if !windowArrangementSelected(selected, id, restrict) {
			continue
		}
		if profile := browsers.profiles[directory]; profile != nil {
			targets = append(targets, target{id, profile})
		}
	}
	browsers.mu.Unlock()
	slices.SortFunc(targets, func(left, right target) int {
		if arrangement.descending {
			return cmp.Compare(right.id, left.id)
		}
		return cmp.Compare(left.id, right.id)
	})
	left, top := arrangement.x, arrangement.y
	column, rowHeight := 0, 0
	arranged := 0
	for _, item := range targets {
		item.profile.mu.Lock()
		if automatic {
			browsers.mu.Lock()
			current := browsers.arrangementRevision == revision
			browsers.mu.Unlock()
			if !current {
				item.profile.mu.Unlock()
				return arranged
			}
		}
		width, height := arrangement.width, arrangement.height
		if mode == "diagonal" {
			left, top = diagonalWindowPosition(arrangement, arranged)
			width, height = 800, 600
		} else if mode == "flexable" {
			left, top, width, height = flexableWindowBounds(arrangement, len(targets), arranged)
		}
		if browser := item.profile.browser; browser != nil && !browser.closed.Load() {
			for _, page := range browser.context.Pages() {
				if !page.IsClosed() {
					size, err := setAccountWindowBounds(page, left, top, width, height)
					if err != nil {
						log.Printf("arrange account browser window: %v", err)
					}
					arranged++
					if mode == "box" {
						// Chromium can expand a window to its native minimum size.
						left += size.width + arrangement.spacingX
						rowHeight = max(rowHeight, size.height)
						column++
						if column == arrangement.columns {
							left, top = arrangement.x, top+rowHeight+arrangement.spacingY
							column, rowHeight = 0, 0
						}
					}
					break
				}
			}
		}
		item.profile.mu.Unlock()
	}
	return arranged
}

func windowArrangementSelected(selected map[int64]struct{}, id int64, restrict bool) bool {
	if !restrict {
		return true
	}
	_, ok := selected[id]
	return ok
}

func diagonalWindowPosition(arrangement windowArrangement, index int) (int, int) {
	return arrangement.x + index*arrangement.offsetX, arrangement.y + index*arrangement.offsetY
}

func flexableWindowBounds(arrangement windowArrangement, total, index int) (int, int, int, int) {
	if total <= 0 {
		total = 1
	}
	cols := max(1, int(math.Ceil(math.Sqrt(float64(total)))))
	rows := max(1, (total+cols-1)/cols)
	workW, workH := 1920, 1040
	cellW := max(100, (workW-(cols-1)*arrangement.spacingX)/cols)
	cellH := max(100, (workH-(rows-1)*arrangement.spacingY)/rows)
	colIdx := index % cols
	rowIdx := index / cols
	return arrangement.x + colIdx*(cellW+arrangement.spacingX),
		arrangement.y + rowIdx*(cellH+arrangement.spacingY),
		cellW, cellH
}

type accountWindowSize struct {
	width, height int
}

func setAccountWindowBounds(page playwright.Page, left, top, width, height int) (accountWindowSize, error) {
	requested := accountWindowSize{width, height}
	cdp, err := page.Context().NewCDPSession(page)
	if err != nil {
		return requested, err
	}
	defer cdp.Detach()
	result, err := cdp.Send("Browser.getWindowForTarget", nil)
	if err != nil {
		return requested, err
	}
	fields, _ := result.(map[string]any)
	window, ok := fields["windowId"].(float64)
	if !ok {
		return requested, errors.New("missing browser window")
	}
	current, _ := fields["bounds"].(map[string]any)
	if state, _ := current["windowState"].(string); state != "" && state != "normal" {
		_, err = cdp.Send("Browser.setWindowBounds", map[string]any{
			"windowId": window, "bounds": map[string]any{"windowState": "normal"},
		})
		if err != nil {
			return requested, err
		}
	}
	_, err = cdp.Send("Browser.setWindowBounds", map[string]any{
		"windowId": window,
		"bounds":   map[string]any{"left": left, "top": top, "width": width, "height": height},
	})
	if err != nil {
		return requested, err
	}
	result, err = cdp.Send("Browser.getWindowBounds", map[string]any{"windowId": window})
	if err != nil {
		return requested, err
	}
	fields, _ = result.(map[string]any)
	actual, _ := fields["bounds"].(map[string]any)
	actualWidth, widthOK := actual["width"].(float64)
	actualHeight, heightOK := actual["height"].(float64)
	if !widthOK || !heightOK || actualWidth < 1 || actualHeight < 1 {
		return requested, errors.New("missing actual browser window size")
	}
	return accountWindowSize{int(actualWidth), int(actualHeight)}, nil
}
