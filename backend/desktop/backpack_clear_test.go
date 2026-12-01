package main

import (
	"context"
	"strings"
	"testing"

	"github.com/mxschmitt/playwright-go"
)

type backpackClearPageFixture struct {
	playwright.Page
	responseHandler func(playwright.Response)
	mineBody        string
	consume         func(gift string, unit int) string
	mouse           backpackClearMouseFixture
	keyboard        backpackClearKeyboardFixture
	frame           backpackClearFrameFixture
	events          []string
	waits           []float64
}

func (p *backpackClearPageFixture) Title() (string, error) {
	return "测试主播的直播间 - 抖音直播", nil
}

func (p *backpackClearPageFixture) WaitForFunction(script string, _ any, _ ...playwright.PageWaitForFunctionOptions) (playwright.JSHandle, error) {
	p.events = append(p.events, "waitForFunction")
	if script != backpackBagPanelScript {
		p.events = append(p.events, "unexpectedWaitForFunction")
	}
	return nil, nil
}

func (p *backpackClearPageFixture) Evaluate(script string, _ ...any) (any, error) {
	switch script {
	case backpackMoreCenterScript:
		return map[string]any{"x": float64(10), "y": float64(20)}, nil
	case backpackBagTabScript:
		return map[string]any{"x": float64(30), "y": float64(40)}, nil
	case backpackCloseScript:
		return map[string]any{"x": float64(50), "y": float64(60)}, nil
	default:
		return nil, nil
	}
}

func (p *backpackClearPageFixture) Mouse() playwright.Mouse {
	p.mouse.page = p
	return &p.mouse
}

func (p *backpackClearPageFixture) Keyboard() playwright.Keyboard {
	p.keyboard.page = p
	return &p.keyboard
}

func (p *backpackClearPageFixture) Frames() []playwright.Frame {
	p.frame.page = p
	return []playwright.Frame{&p.frame}
}

func (p *backpackClearPageFixture) WaitForTimeout(timeout float64) {
	p.waits = append(p.waits, timeout)
}

func (p *backpackClearPageFixture) OnResponse(handler func(playwright.Response)) {
	p.responseHandler = handler
}

func (p *backpackClearPageFixture) RemoveListener(string, any) {
	p.responseHandler = nil
}

func (p *backpackClearPageFixture) emitResponse(path, body string) {
	if p.responseHandler != nil {
		p.responseHandler(backpackClearResponseFixture{path: path, body: body})
	}
}

type backpackClearResponseFixture struct {
	playwright.Response
	path string
	body string
}

func (r backpackClearResponseFixture) URL() string { return "https://live.douyin.com" + r.path }
func (r backpackClearResponseFixture) Body() ([]byte, error) {
	return []byte(r.body), nil
}

type backpackClearMouseFixture struct {
	playwright.Mouse
	page *backpackClearPageFixture
}

func (m *backpackClearMouseFixture) Up(...playwright.MouseUpOptions) error {
	m.page.events = append(m.page.events, "mouse.up")
	return nil
}

func (m *backpackClearMouseFixture) Click(x, y float64, _ ...playwright.MouseClickOptions) error {
	m.page.events = append(m.page.events, "mouse.click")
	switch {
	case x == 10 && y == 20:
		body := m.page.mineBody
		if body == "" {
			body = `{"data":{"prop_lists":[
			{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","diamond_count":1}},
			{"name":"玫瑰","count":1,"prop_def_id":"g2","gift":{"id":"g2","diamond_count":10}}
		]}}`
		}
		m.page.emitResponse("/webcast/props/mine/", body)
	case x == 50 && y == 60:
		m.page.events = append(m.page.events, "close")
	}
	return nil
}

func (m *backpackClearMouseFixture) Move(float64, float64, ...playwright.MouseMoveOptions) error {
	m.page.events = append(m.page.events, "mouse.move")
	return nil
}

type backpackClearKeyboardFixture struct {
	playwright.Keyboard
	page *backpackClearPageFixture
}

func (k *backpackClearKeyboardFixture) Press(string, ...playwright.KeyboardPressOptions) error {
	k.page.events = append(k.page.events, "keyboard.escape")
	return nil
}

type backpackClearFrameFixture struct {
	playwright.Frame
	page     *backpackClearPageFixture
	detached bool
	units    map[string]int
}

func (f *backpackClearFrameFixture) IsDetached() bool { return f.detached }

func (f *backpackClearFrameFixture) Evaluate(expression string, _ ...any) (any, error) {
	if f.units == nil {
		f.units = map[string]int{}
	}
	switch {
	case strings.Contains(expression, `const target = "小心心";`):
		f.units["小心心"]++
		f.page.events = append(f.page.events, "click.小心心")
		if f.page.consume != nil {
			f.page.emitResponse("/webcast/props/consume/", f.page.consume("小心心", f.units["小心心"]))
		} else if f.units["小心心"] == 1 {
			f.page.emitResponse("/webcast/props/consume/", `{"data":{"result":true,"msg_id":"m1"}}`)
		} else {
			f.page.emitResponse("/webcast/props/consume/", `{"status_code":90501,"data":{"result":true,"message":"库存不足"}}`)
		}
		return map[string]any{"clicked": true, "mode": "exact"}, nil
	case strings.Contains(expression, `const target = "玫瑰";`):
		f.units["玫瑰"]++
		f.page.events = append(f.page.events, "click.玫瑰")
		if f.page.consume != nil {
			f.page.emitResponse("/webcast/props/consume/", f.page.consume("玫瑰", f.units["玫瑰"]))
		} else {
			f.page.emitResponse("/webcast/props/consume/", `{"status_code":10001,"data":{"result":false}}`)
		}
		return map[string]any{"clicked": true, "mode": "exact"}, nil
	default:
		return map[string]any{"clicked": false, "mode": "not-found"}, nil
	}
}

func TestClearBackpackGiftsMatchesOriginalUnitReceipts(t *testing.T) {
	page := &backpackClearPageFixture{}
	result, err := clearBackpackGiftsPage(context.Background(), page, nil, func() error { return nil })
	if err != nil {
		t.Fatal(err)
	}
	if result.ClickCount != 3 || result.StockOutCount != 1 || result.UnconfirmedCount != 1 || result.ClickedCount != 1 {
		t.Fatalf("counts = click %d, stockOut %d, unconfirmed %d, clicked %d", result.ClickCount, result.StockOutCount, result.UnconfirmedCount, result.ClickedCount)
	}
	if result.SentByGift["小心心"] != 1 || result.SentByGift["玫瑰"] != 0 {
		t.Fatalf("sentByGift = %#v", result.SentByGift)
	}
	if result.SentDiamondTotal != 1 || len(result.SentRecords) != 1 || result.SentRecords[0].MsgID != "m1" {
		t.Fatalf("sent records = %#v, total = %v", result.SentRecords, result.SentDiamondTotal)
	}
	if result.Room.AnchorName != "测试主播" || result.Room.Source != "title" || !result.Success || result.Reason != "done" {
		t.Fatalf("result = %+v", result)
	}
	if len(result.APIGifts) != 2 || result.APIGifts[0].GiftID != "g1" || result.APIGifts[1].DiamondCount != 10 {
		t.Fatalf("apiGifts = %#v", result.APIGifts)
	}
	if !containsString(page.events, "click.小心心") || !containsString(page.events, "click.玫瑰") || !containsString(page.events, "close") || !containsString(page.events, "keyboard.escape") {
		t.Fatalf("events = %#v", page.events)
	}
	if containsString(page.events, "mouse.move") {
		t.Fatalf("original sequence must not move the mouse before clicking: %#v", page.events)
	}
	if !containsFloat(page.waits, 1500) || countFloat(page.waits, 400) != 3 {
		t.Fatalf("waits = %#v", page.waits)
	}
}

func TestBackpackGiftsFromMineDiamondValueBoundaries(t *testing.T) {
	for _, test := range []struct {
		name       string
		body       string
		wantValue  float64
		wantSource string
	}{
		{
			name:       "missing",
			body:       `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心"}}]}}`,
			wantValue:  0,
			wantSource: "unknown",
		},
		{
			name:       "null",
			body:       `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心","diamond_count":null}}]}}`,
			wantValue:  0,
			wantSource: "unknown",
		},
		{
			name:       "zero",
			body:       `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心","diamond_count":0,"diamond":0}}]}}`,
			wantValue:  0,
			wantSource: "unknown",
		},
		{
			name:       "negative",
			body:       `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心","diamond_count":-1}}]}}`,
			wantValue:  0,
			wantSource: "unknown",
		},
		{
			name:       "bad string",
			body:       `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心","diamond_count":"abc"}}]}}`,
			wantValue:  0,
			wantSource: "unknown",
		},
		{
			name:       "diamond only",
			body:       `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心","diamond":7}}]}}`,
			wantValue:  0,
			wantSource: "unknown",
		},
		{
			name:       "number",
			body:       `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心","diamond_count":5}}]}}`,
			wantValue:  5,
			wantSource: "api",
		},
		{
			name:       "numeric string",
			body:       `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心","diamond_count":"5"}}]}}`,
			wantValue:  5,
			wantSource: "api",
		},
		{
			name:       "decimal string",
			body:       `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心","diamond_count":"5.5"}}]}}`,
			wantValue:  5.5,
			wantSource: "api",
		},
	} {
		t.Run(test.name, func(t *testing.T) {
			gifts := backpackGiftsFromMine([]byte(test.body))
			if len(gifts) != 1 {
				t.Fatalf("gifts = %#v", gifts)
			}
			if gifts[0].DiamondCount != test.wantValue || gifts[0].DiamondSource != test.wantSource {
				t.Fatalf("diamond = %v/%q, want %v/%q", gifts[0].DiamondCount, gifts[0].DiamondSource, test.wantValue, test.wantSource)
			}
		})
	}
}

func TestClearBackpackGiftsCountsEachUnknownDiamondValue(t *testing.T) {
	page := &backpackClearPageFixture{
		mineBody: `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心"}}]}}`,
		consume: func(_ string, unit int) string {
			return `{"data":{"result":true,"msg_id":"unknown-` + string(rune('0'+unit)) + `"}}`
		},
	}
	result, err := clearBackpackGiftsPage(context.Background(), page, nil, func() error { return nil })
	if err != nil {
		t.Fatal(err)
	}
	if !result.Success || result.ClickedCount != 2 || result.ClickCount != 2 {
		t.Fatalf("result = %+v", result)
	}
	if result.UnknownValueCount != 2 || result.SentDiamondTotal != 0 || result.SentValueByGift["小心心"] != 0 {
		t.Fatalf("unknown value result = %+v", result)
	}
	if len(result.SentRecords) != 2 {
		t.Fatalf("sent records = %#v", result.SentRecords)
	}
	for _, record := range result.SentRecords {
		if record.UnitDiamond != 0 || record.ValueSource != "unknown" {
			t.Fatalf("record = %+v", record)
		}
	}
}

func TestClearBackpackGiftsKeepsDecimalDiamondTotal(t *testing.T) {
	page := &backpackClearPageFixture{
		mineBody: `{"data":{"prop_lists":[{"name":"小心心","count":2,"prop_def_id":"g1","gift":{"id":"g1","name":"小心心","diamond_count":"5.5"}}]}}`,
		consume: func(_ string, unit int) string {
			return `{"data":{"result":true,"msg_id":"decimal-` + string(rune('0'+unit)) + `"}}`
		},
	}
	result, err := clearBackpackGiftsPage(context.Background(), page, nil, func() error { return nil })
	if err != nil {
		t.Fatal(err)
	}
	if result.UnknownValueCount != 0 || result.SentDiamondTotal != 11 || result.SentValueByGift["小心心"] != 11 {
		t.Fatalf("decimal result = %+v", result)
	}
	if len(result.SentRecords) != 2 {
		t.Fatalf("sent records = %#v", result.SentRecords)
	}
	for _, record := range result.SentRecords {
		if record.UnitDiamond != 5.5 || record.ValueSource != "api" {
			t.Fatalf("record = %+v", record)
		}
	}
}

func TestParseBackpackConsumeMatchesOriginalReceipts(t *testing.T) {
	for _, test := range []struct {
		name, body      string
		confirmed       bool
		stockOut, msgID bool
		msg             string
	}{
		{"confirmed", `{"data":{"result":true,"msg_id":"m9"}}`, true, false, true, "m9"},
		{"top msg id", `{"data":{"result":true},"msg_id":"top"}`, true, false, true, "top"},
		{"stock out", `{"status_code":90501,"data":{"result":true}}`, true, true, false, ""},
		{"string stock out", `{"status_code":"90501","data":{"result":false}}`, false, true, false, ""},
		{"ordinary failure", `{"status_code":10001,"data":{"result":false}}`, false, false, false, ""},
		{"invalid", `{`, false, false, false, ""},
	} {
		t.Run(test.name, func(t *testing.T) {
			confirmed, stockOut, msgID := parseBackpackConsume([]byte(test.body))
			if confirmed != test.confirmed || stockOut != test.stockOut || (msgID != "") != test.msgID || (test.msgID && msgID != test.msg) {
				t.Fatalf("parse = confirmed %v, stockOut %v, msgID %q", confirmed, stockOut, msgID)
			}
		})
	}
}

func containsString(values []string, target string) bool {
	for _, value := range values {
		if value == target {
			return true
		}
	}
	return false
}

func containsFloat(values []float64, target float64) bool {
	return countFloat(values, target) != 0
}

func countFloat(values []float64, target float64) int {
	count := 0
	for _, value := range values {
		if value == target {
			count++
		}
	}
	return count
}
