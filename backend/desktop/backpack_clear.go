package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"regexp"
	"strconv"
	"strings"
	"time"

	"github.com/mxschmitt/playwright-go"
)

var backpackAnchorTitle = regexp.MustCompile(`^(.+?)(正在直播|的直播间|直播间| - 抖音|－抖音)`)
var errBackpackWindowBusy = errors.New("account window has an active live task")

type backpackClearGift struct {
	Name          string  `json:"name"`
	Qty           int     `json:"qty"`
	NextExpire    int64   `json:"nextExpire"`
	PropDefID     string  `json:"propDefId"`
	DiamondCount  float64 `json:"diamondCount"`
	DiamondSource string  `json:"diamondSource"`
	GiftID        string  `json:"giftId"`
	ImageURL      string  `json:"imageUrl"`
}

type backpackClearRecord struct {
	GiftID      string  `json:"giftId"`
	GiftName    string  `json:"giftName"`
	GiftImage   string  `json:"giftImage"`
	UnitDiamond float64 `json:"unitDiamond"`
	ValueSource string  `json:"valueSource"`
	MsgID       string  `json:"msgId"`
	SentAt      int64   `json:"sentAt"`
}

type backpackClearRoom struct {
	RoomTitle  string `json:"roomTitle"`
	AnchorName string `json:"anchorName"`
	Source     string `json:"source"`
}

type backpackClearResult struct {
	Success           bool                  `json:"success"`
	ClickedCount      int                   `json:"clickedCount"`
	ClickCount        int                   `json:"clickCount"`
	UnconfirmedCount  int                   `json:"unconfirmedCount"`
	StockOutCount     int                   `json:"stockOutCount"`
	SentByGift        map[string]int        `json:"sentByGift"`
	SentValueByGift   map[string]float64    `json:"sentValueByGift"`
	SentDiamondTotal  float64               `json:"sentDiamondTotal"`
	UnknownValueCount int                   `json:"unknownValueCount"`
	SentRecords       []backpackClearRecord `json:"sentRecords"`
	Room              backpackClearRoom     `json:"room"`
	APIGifts          []backpackClearGift   `json:"apiGifts"`
	Reason            string                `json:"reason"`
}

const (
	backpackMoreVisibleScript = `(() => {
	const isVisible = (el) => !!(el && el.getClientRects && el.getClientRects().length);
	let classHits = 0;
	for (const btn of document.querySelectorAll('div.e6kEVm7K')) {
		const txt = btn.querySelector('div')?.textContent?.trim() || '';
		if (txt === '更多' || txt.includes('更多')) {
			classHits += 1;
			if (isVisible(btn)) return { ready: true, classHits, textHits: 0, url: location.href };
		}
	}
	let textHits = 0;
	for (const el of Array.from(document.querySelectorAll('span, div, button'))) {
		if ((el.textContent?.trim() || '') === '更多') {
			textHits += 1;
			if (isVisible(el)) return { ready: true, classHits, textHits, url: location.href };
		}
	}
	return { ready: false, classHits, textHits, url: location.href };
})()`

	backpackMoreCenterScript = `(() => {
	const isVisible = (el) => !!(el && el.getClientRects && el.getClientRects().length);
	const center = (rect) => ({
		x: rect.left + rect.width / 2,
		y: rect.top + rect.height / 2,
		w: rect.width,
		h: rect.height
	});
	for (const btn of document.querySelectorAll('div.e6kEVm7K')) {
		const txt = btn.querySelector('div')?.textContent?.trim() || '';
		if ((txt === '更多' || txt.includes('更多')) && isVisible(btn)) {
			return center(btn.getBoundingClientRect());
		}
	}
	for (const el of Array.from(document.querySelectorAll('span, div, button'))) {
		const t = el.textContent?.trim() || '';
		if (t === '更多' && isVisible(el)) return center(el.getBoundingClientRect());
	}
	return null;
})()`

	backpackBagPanelScript = `(() => {
	const hasBagTab = Array.from(document.querySelectorAll('div, span, [role="tab"]')).some((el) => {
		const t = el.textContent?.trim() || '';
		return t === '背包' || t.includes('背包');
	});
	const hasBagItems = Array.from(document.querySelectorAll('div.MpMjTPWU')).some((el) =>
		/[xX×]\d+/.test(el.textContent || '')
	);
	return hasBagTab || hasBagItems;
})()`

	backpackBagTabScript = `(() => {
	const isVisible = (el) => !!(el && el.getClientRects && el.getClientRects().length);
	const center = (el) => {
		const rect = el.getBoundingClientRect();
		return {
			x: rect.left + rect.width / 2,
			y: rect.top + rect.height / 2,
			w: rect.width,
			h: rect.height,
			tag: el.tagName
		};
	};
	for (const el of Array.from(document.querySelectorAll('[role="tab"]'))) {
		const text = el.textContent?.trim() || '';
		if ((text === '背包' || text.includes('背包')) && isVisible(el)) return center(el);
	}
	for (const el of Array.from(document.querySelectorAll('div, span'))) {
		const t = el.textContent?.trim() || '';
		if (t === '背包' && isVisible(el) && el.children.length === 0) return center(el);
	}
	return null;
})()`

	backpackCloseScript = `(() => {
	const isVisible = (el) => !!(el && el.getClientRects && el.getClientRects().length);
	const candidates = [];
	const closePath = document.querySelector('path[d="M9 17l8-8M9 9l8 8"]');
	if (closePath) {
		const svg = closePath.closest('svg');
		if (svg && isVisible(svg)) candidates.push(svg);
		if (isVisible(closePath)) candidates.push(closePath);
	}
	const sels = [
		'svg path[d="M9 17l8-8M9 9l8 8"]',
		'[class*="close"][class*="gift"] svg',
		'[class*="gift"] [class*="close"] svg',
		'[aria-label="Close"]',
		'[aria-label="关闭"]'
	];
	for (const sel of sels) {
		const el = document.querySelector(sel);
		if (el && isVisible(el)) candidates.push(el);
	}
	const target =
		candidates.find((el) => {
			const rect = el.getBoundingClientRect();
			return rect.width > 0 && rect.height > 0 && rect.width <= 80 && rect.height <= 80;
		}) || candidates.find(Boolean);
	if (!target) return null;
	const rect = target.getBoundingClientRect();
	return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
})()`

	backpackGiftCardTemplate = `(() => {
	const target = %s;
	const names = %s;
	const normalize = (value) =>
		String(value || '')
			.normalize('NFKC')
			.replace(/\s+/g, '')
			.replace(/[（(][^）)]*[）)]$/, '')
			.trim();
	const targetKey = normalize(target);
	const apiEntries = names.map((name) => ({ name, normalized: normalize(name) })).filter((item) => item.normalized);
	const visible = (el) => {
		if (!el || !el.getClientRects?.().length) return false;
		const style = getComputedStyle(el);
		return style.display !== 'none' && style.visibility !== 'hidden' && style.opacity !== '0';
	};
	const roots = Array.from(document.querySelectorAll('[role="tabpanel"]')).filter(
		(el) => el.getAttribute('aria-hidden') !== 'true' && visible(el)
	);
	if (!roots.length) roots.push(document.body);

	const localValues = (card) => {
		const values = [];
		for (const img of Array.from(card.querySelectorAll('img'))) {
			values.push(normalize(img.getAttribute('alt') || ''));
			values.push(normalize(img.getAttribute('title') || ''));
		}
		for (const el of Array.from(card.querySelectorAll('span,div,p'))) {
			if (!el.children.length && visible(el)) values.push(normalize(el.textContent || ''));
		}
		return values.filter(Boolean);
	};

	const cardForAnchor = (anchor, root) => {
		let current = anchor.tagName === 'IMG' ? anchor.parentElement : anchor;
		while (current && current !== root && current !== document.body) {
			const rect = current.getBoundingClientRect();
			const text = current.textContent || '';
			if (current.querySelector('img') && text.includes('过期') && rect.width > 20 && rect.height > 20) {
				const values = localValues(current);
				const namesInCard = new Set();
				for (const entry of apiEntries) {
					if (values.some((value) => value === entry.normalized)) namesInCard.add(entry.name);
				}
				if (!namesInCard.size || (namesInCard.size === 1 && namesInCard.has(target))) return current;
			}
			current = current.parentElement;
		}
		return null;
	};

	for (const root of roots) {
		const anchors = [];
		for (const img of Array.from(root.querySelectorAll('img')).filter(visible)) {
			const imageName = normalize(img.getAttribute('alt') || img.getAttribute('title') || '');
			if (imageName) anchors.push({ el: img, value: imageName });
		}
		for (const el of Array.from(root.querySelectorAll('span,div,p')).filter(visible)) {
			if (!el.children.length) {
				const value = normalize(el.textContent || '');
				if (value) anchors.push({ el, value });
			}
		}

		for (const anchor of anchors.filter((item) => item.value === targetKey)) {
			const card = cardForAnchor(anchor.el, root);
			if (card) {
				card.click();
				return { clicked: true, mode: 'exact' };
			}
		}

		const fuzzyCards = [];
		for (const anchor of anchors.filter(
			(item) => item.value.includes(targetKey) || targetKey.includes(item.value)
		)) {
			if (anchor.value.length < 2) continue;
			const card = cardForAnchor(anchor.el, root);
			if (card && !fuzzyCards.includes(card)) fuzzyCards.push(card);
		}
		if (fuzzyCards.length === 1) {
			fuzzyCards[0].click();
			return { clicked: true, mode: 'unique-fuzzy' };
		}
	}
	return { clicked: false, mode: 'not-found' };
})()`
)

var errBackpackClearNoFrame = errors.New("没有可用的直播间页面")

func (workspace *Workspace) ClearBackpackGifts(ctx context.Context, windowID int64, input string, giftNames []string, closeAfterRun bool) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	input = strings.TrimSpace(input)
	destination, valid := officialLiveURL(input)
	if !valid || destination == liveHome || !strings.HasPrefix(input, "https://") {
		return apiResponse{Code: 400, Message: "请填写有效的抖音直播间地址，例如 https://live.douyin.com/123456"}
	}
	names := make([]string, 0, len(giftNames))
	for _, name := range giftNames {
		name = strings.TrimSpace(name)
		if name != "" {
			names = append(names, name)
		}
	}
	var cleared backpackClearResult
	var message string
	sessionCheck := workspace.browserSessionCheck(ctx, token)
	checkWindow := func() error {
		if err := sessionCheck(); err != nil {
			return err
		}
		workspace.mu.Lock()
		defer workspace.mu.Unlock()
		for _, job := range workspace.liveLottery {
			if job.windowID == windowID {
				return errBackpackWindowBusy
			}
		}
		return nil
	}
	err := workspace.browsers.useProfile(directory, true, checkWindow, func(profile *browserProfile) error {
		browser, _, err := workspace.browsers.browserForProfile(directory, profile, checkWindow)
		if err != nil {
			return err
		}
		var page playwright.Page
		if pages := browser.context.Pages(); len(pages) != 0 {
			page = pages[0]
		} else {
			page, err = browser.context.NewPage()
		}
		if err == nil {
			if err = navigatePlaywrightPage(page, destination, playwright.PageGotoOptions{
				WaitUntil: playwright.WaitUntilStateDomcontentloaded, Timeout: playwright.Float(60_000),
			}); err == nil {
				cleared, err = clearBackpackGiftsPage(ctx, page, names, checkWindow)
			}
		}
		if closeAfterRun && checkWindow() == nil {
			if closeErr := profile.closeBrowser(); closeErr != nil && err == nil {
				message = "已清空背包，窗口关闭失败"
			}
		}
		return err
	})
	if errors.Is(err, errBackpackWindowBusy) {
		return apiResponse{Code: 200, Message: "窗口正在跑任务，已跳过", Data: json.RawMessage(`{"skipped":true}`)}
	}
	if err != nil {
		return browserOpenResponse(err)
	}
	data, _ := json.Marshal(cleared)
	return apiResponse{Code: 200, Message: message, Data: data}
}

type backpackResponseWaiter struct {
	channel chan playwright.Response
	remove  func()
}

func watchBackpackResponse(page playwright.Page, path string) backpackResponseWaiter {
	channel := make(chan playwright.Response, 8)
	handler := func(response playwright.Response) {
		if response == nil || !strings.Contains(response.URL(), path) {
			return
		}
		select {
		case channel <- response:
		default:
		}
	}
	page.OnResponse(handler)
	return backpackResponseWaiter{
		channel: channel,
		remove:  func() { page.RemoveListener("response", handler) },
	}
}

func backpackCenter(page playwright.Page, script string) (float64, float64, bool) {
	value, err := page.Evaluate(script)
	if err != nil {
		return 0, 0, false
	}
	center, ok := value.(map[string]any)
	if !ok {
		return 0, 0, false
	}
	x, xOK := center["x"].(float64)
	y, yOK := center["y"].(float64)
	if !xOK || !yOK {
		return 0, 0, false
	}
	return x, y, true
}

func clickBackpackCenter(page playwright.Page, script string) bool {
	x, y, ok := backpackCenter(page, script)
	if !ok {
		return false
	}
	if err := page.Mouse().Up(); err != nil {
		return false
	}
	return page.Mouse().Click(x, y) == nil
}

type backpackMineReply struct {
	Data struct {
		PropLists []struct {
			Name       string `json:"name"`
			Count      int    `json:"count"`
			NextExpire int64  `json:"next_expire"`
			PropDefID  string `json:"prop_def_id"`
			Icon       string `json:"icon"`
			Gift       struct {
				ID           string          `json:"id"`
				Name         string          `json:"name"`
				DiamondCount json.RawMessage `json:"diamond_count"`
				Icon         string          `json:"icon"`
				ImageURL     string          `json:"image_url"`
				Image        struct {
					URLs []string `json:"url_list"`
				} `json:"image"`
			} `json:"gift"`
		} `json:"prop_lists"`
	} `json:"data"`
}

func backpackDiamondValue(raw json.RawMessage) (float64, string) {
	if len(raw) == 0 || string(raw) == "null" {
		return 0, "unknown"
	}
	var number float64
	if json.Unmarshal(raw, &number) == nil && number > 0 {
		return number, "api"
	}
	var text string
	if json.Unmarshal(raw, &text) == nil {
		if number, err := strconv.ParseFloat(strings.TrimSpace(text), 64); err == nil && number > 0 {
			return number, "api"
		}
	}
	return 0, "unknown"
}

func backpackGiftsFromMine(body []byte) []backpackClearGift {
	var reply backpackMineReply
	if json.Unmarshal(body, &reply) != nil {
		return nil
	}
	gifts := make([]backpackClearGift, 0, len(reply.Data.PropLists))
	for _, item := range reply.Data.PropLists {
		name := item.Name
		if name == "" {
			name = item.Gift.Name
		}
		diamond, diamondSource := backpackDiamondValue(item.Gift.DiamondCount)
		giftID := item.Gift.ID
		if giftID == "" {
			giftID = item.PropDefID
		}
		image := ""
		if len(item.Gift.Image.URLs) != 0 {
			image = item.Gift.Image.URLs[0]
		} else if item.Gift.ImageURL != "" {
			image = item.Gift.ImageURL
		} else if item.Gift.Icon != "" {
			image = item.Gift.Icon
		} else if item.Icon != "" {
			image = item.Icon
		}
		gifts = append(gifts, backpackClearGift{
			Name:          name,
			Qty:           item.Count,
			NextExpire:    item.NextExpire,
			PropDefID:     item.PropDefID,
			DiamondCount:  diamond,
			DiamondSource: diamondSource,
			GiftID:        giftID,
			ImageURL:      image,
		})
	}
	return gifts
}

type backpackConsumeReply struct {
	StatusCode any    `json:"status_code"`
	MsgID      string `json:"msg_id"`
	Data       struct {
		Result  bool   `json:"result"`
		MsgID   string `json:"msg_id"`
		Message string `json:"message"`
	} `json:"data"`
}

func backpackStatusCode(value any) int {
	switch typed := value.(type) {
	case float64:
		return int(typed)
	case int:
		return typed
	case json.Number:
		number, _ := typed.Int64()
		return int(number)
	case string:
		number, _ := strconv.Atoi(strings.TrimSpace(typed))
		return number
	default:
		return 0
	}
}

func parseBackpackConsume(body []byte) (result bool, notEnough bool, msgID string) {
	var reply backpackConsumeReply
	if json.Unmarshal(body, &reply) != nil {
		return false, false, ""
	}
	msgID = reply.Data.MsgID
	if msgID == "" {
		msgID = reply.MsgID
	}
	return reply.Data.Result, backpackStatusCode(reply.StatusCode) == 90501, msgID
}

func backpackGiftCardScript(target string, names []string) string {
	targetJSON, _ := json.Marshal(target)
	namesJSON, _ := json.Marshal(names)
	return fmt.Sprintf(backpackGiftCardTemplate, targetJSON, namesJSON)
}

func clearBackpackGiftsPage(ctx context.Context, page playwright.Page, requested []string, check func() error) (backpackClearResult, error) {
	result := backpackClearResult{
		SentByGift:      map[string]int{},
		SentValueByGift: map[string]float64{},
		SentRecords:     []backpackClearRecord{},
		Reason:          "done",
	}
	title, _ := page.Title()
	result.Room = backpackClearRoom{RoomTitle: title, Source: "title"}
	if parts := backpackAnchorTitle.FindStringSubmatch(title); parts != nil {
		result.Room.AnchorName = strings.TrimSpace(parts[1])
	}

	mine := watchBackpackResponse(page, "/webcast/props/mine/")
	defer mine.remove()
	if !clickBackpackCenter(page, backpackMoreCenterScript) {
		result.Reason = "more_button_unclickable"
		return result, errBackpackClearNoFrame
	}

	select {
	case response := <-mine.channel:
		if body, err := response.Body(); err == nil {
			result.APIGifts = backpackGiftsFromMine(body)
		}
	case <-time.After(20 * time.Second):
		result.Reason = "backpack_api_timeout"
		return result, nil
	case <-ctx.Done():
		return result, errBrowserSessionChanged
	}
	if err := check(); err != nil {
		return result, err
	}

	if _, err := page.WaitForFunction(backpackBagPanelScript, nil, playwright.PageWaitForFunctionOptions{
		Timeout: playwright.Float(60_000), Polling: float64(300),
	}); err != nil {
		result.Reason = "backpack_panel_missing"
		return result, err
	}
	if !clickBackpackCenter(page, backpackBagTabScript) {
		result.Reason = "backpack_tab_unclickable"
		return result, nil
	}
	page.WaitForTimeout(1500)

	names := make([]string, 0, len(result.APIGifts))
	for _, gift := range result.APIGifts {
		names = append(names, gift.Name)
		if _, ok := result.SentByGift[gift.Name]; !ok {
			result.SentByGift[gift.Name] = 0
		}
		if _, ok := result.SentValueByGift[gift.Name]; !ok {
			result.SentValueByGift[gift.Name] = 0
		}
	}
	wanted := map[string]bool{}
	for _, name := range requested {
		wanted[name] = true
	}
giftLoop:
	for _, gift := range result.APIGifts {
		if len(wanted) != 0 && !wanted[gift.Name] {
			continue
		}
	unitLoop:
		for unit := 0; unit < gift.Qty; unit++ {
			if err := check(); err != nil {
				return result, err
			}
			consume := watchBackpackResponse(page, "/webcast/props/consume/")
			frames := page.Frames()
			var target playwright.Frame
			for _, frame := range frames {
				if frame != nil && !frame.IsDetached() {
					target = frame
					break
				}
			}
			if target == nil {
				consume.remove()
				result.Reason = "frame_missing"
				break giftLoop
			}
			clicked, err := target.Evaluate(backpackGiftCardScript(gift.Name, names))
			if err != nil {
				consume.remove()
				result.Reason = "gift_card_error"
				break giftLoop
			}
			hit := false
			if reply, ok := clicked.(map[string]any); ok {
				hit, _ = reply["clicked"].(bool)
			}
			if !hit {
				consume.remove()
				break
			}
			select {
			case response := <-consume.channel:
				body, bodyErr := response.Body()
				consume.remove()
				result.ClickCount++
				confirmed, notEnough, msgID := false, false, ""
				if bodyErr == nil {
					confirmed, notEnough, msgID = parseBackpackConsume(body)
				}
				if notEnough {
					result.StockOutCount++
					page.WaitForTimeout(400)
					break unitLoop
				}
				if !confirmed {
					result.UnconfirmedCount++
					page.WaitForTimeout(400)
					break unitLoop
				}
				result.SentByGift[gift.Name]++
				result.SentValueByGift[gift.Name] += gift.DiamondCount
				result.SentDiamondTotal += gift.DiamondCount
				if gift.DiamondSource == "unknown" {
					result.UnknownValueCount++
				}
				result.SentRecords = append(result.SentRecords, backpackClearRecord{
					GiftID:      gift.GiftID,
					GiftName:    gift.Name,
					GiftImage:   gift.ImageURL,
					UnitDiamond: gift.DiamondCount,
					ValueSource: gift.DiamondSource,
					MsgID:       msgID,
					SentAt:      time.Now().UnixMilli(),
				})
				page.WaitForTimeout(400)
			case <-time.After(8 * time.Second):
				consume.remove()
				result.UnconfirmedCount++
				page.WaitForTimeout(400)
				break unitLoop
			case <-ctx.Done():
				consume.remove()
				return result, errBrowserSessionChanged
			}
		}
	}

	if x, y, ok := backpackCenter(page, backpackCloseScript); ok {
		_ = page.Mouse().Up()
		_ = page.Mouse().Click(x, y)
	}
	_ = page.Keyboard().Press("Escape")
	result.ClickedCount = result.ClickCount - result.UnconfirmedCount - result.StockOutCount
	if result.ClickedCount < 0 {
		result.ClickedCount = 0
	}
	result.Success = result.Reason == "done"
	return result, nil
}
