package main

import (
	"cmp"
	"encoding/json"
	"errors"
	"log"
	"math"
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
	}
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
	browsers.arrangementMu.Lock()
	defer browsers.arrangementMu.Unlock()
	browsers.lifetime.RLock()
	defer browsers.lifetime.RUnlock()
	browsers.mu.Lock()
	if browsers.stopped || browsers.arrangementRevision != revision {
		browsers.mu.Unlock()
		return
	}
	type target struct {
		id      int64
		profile *browserProfile
	}
	arrangement := browsers.windowArrangement
	var targets []target
	for directory, id := range browsers.accountWindowIDs {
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
	for _, item := range targets {
		item.profile.mu.Lock()
		browsers.mu.Lock()
		current := browsers.arrangementRevision == revision
		browsers.mu.Unlock()
		if !current {
			item.profile.mu.Unlock()
			return
		}
		if browser := item.profile.browser; browser != nil && !browser.closed.Load() {
			for _, page := range browser.context.Pages() {
				if !page.IsClosed() {
					size, err := setAccountWindowBounds(page, left, top, arrangement.width, arrangement.height)
					if err != nil {
						log.Printf("arrange account browser window: %v", err)
					}
					// Chromium can expand a window to its native minimum size.
					left += size.width + arrangement.spacingX
					rowHeight = max(rowHeight, size.height)
					column++
					if column == arrangement.columns {
						left, top = arrangement.x, top+rowHeight+arrangement.spacingY
						column, rowHeight = 0, 0
					}
					break
				}
			}
		}
		item.profile.mu.Unlock()
	}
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
