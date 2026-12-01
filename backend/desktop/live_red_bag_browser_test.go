package main

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"testing"
	"time"

	"github.com/mxschmitt/playwright-go"
)

func TestRoomInsufficientBalanceRequiresRechargeText(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	page, err := chromium.NewPage()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = page.Close() })
	for _, test := range []struct {
		name string
		html string
		want bool
	}{
		{"insufficient", `<div id="recharge-web">钻石余额不足</div>`, true},
		{"recharge prompt", `<div id="recharge-web">余额不足，请先充值</div>`, true},
		{"other recharge", `<div id="recharge-web">充值钻石</div>`, false},
		{"outside recharge", `<div>钻石余额不足</div>`, false},
	} {
		t.Run(test.name, func(t *testing.T) {
			if err := page.SetContent(test.html); err != nil {
				t.Fatal(err)
			}
			if got := roomShowsInsufficientBalance(page); got != test.want {
				t.Fatalf("insufficient balance = %t, want %t", got, test.want)
			}
		})
	}
}

func TestPaidRedBagStopsAtRechargeBeforeRecordingParticipation(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	page, err := chromium.NewPage()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = page.Close() })
	const webRID, roomID, redBagID = "12345", "23456", "34567"
	room := taskRoom{WebRID: webRID, RoomID: roomID, RedBagID: redBagID, RedBagSubType: "heart_diamond", EndTime: time.Now().Unix() + 30}
	roomHTML := fmt.Sprintf(`<!doctype html><div id="short_touch_land_redpacket_land"><iframe src="/fixture"></iframe></div>
		<div id="recharge-web"></div><script>fetch(%q)</script>`, redBagDetailsPath+"?room_id="+roomID)
	const panelHTML = `<!doctype html><div class="scale_container">
		<raw-text>红包100共2份送小心心花费1钻石</raw-text>
		<x-view class="snatch_button_container" accessibility-label="抢" user-interaction-enabled="true"
			onclick="parent.document.querySelector('#recharge-web').textContent = '钻石余额不足'">抢</x-view>
		</div>`
	detail := fmt.Sprintf(`{"status_code":0,"data":[{"box_id_str":%q,"title":"钻石红包","send_time":%d,"delay_time":30,"diamond_count":100,"biz_extra":"{\"box_tab_type\":9}"}]}`,
		redBagID, (room.EndTime-30)*1000)
	if err := page.Route("**/*", func(route playwright.Route) {
		switch route.Request().URL() {
		case liveHome + webRID:
			_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("text/html; charset=utf-8"), Body: roomHTML})
		case liveHome + "fixture":
			_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("text/html; charset=utf-8"), Body: panelHTML})
		case liveHome + redBagDetailsPath[1:] + "?room_id=" + roomID:
			_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("application/json"), Body: detail})
		default:
			_ = route.Abort()
		}
	}); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 6*time.Second)
	defer cancel()
	var stages []string
	result := runBrowserRedBag(ctx, page, room, 3, func(stage string, input browserTaskPreparation) apiResponse {
		stages = append(stages, stage)
		if stage == "prepared" && input.spendDiamonds != 1 {
			t.Errorf("prepared spend = %d, want one diamond", input.spendDiamonds)
		}
		return apiResponse{Code: 200}
	})
	if result.status != lotteryInsufficientBalanceStatus || !slices.Equal(stages, []string{"prepared"}) {
		t.Fatalf("browser result = %+v, stages = %v", result, stages)
	}
}

type redBagOpenFixture struct {
	playwright.Page
	clickTimeout float64
	clickDelay   float64
	open         bool
}

func (*redBagOpenFixture) URL() string         { return liveHome + "12345" }
func (*redBagOpenFixture) IsClosed() bool      { return false }
func (*redBagOpenFixture) BringToFront() error { return nil }
func (*redBagOpenFixture) Goto(string, ...playwright.PageGotoOptions) (playwright.Response, error) {
	return nil, nil
}

func (p *redBagOpenFixture) FrameLocator(string) playwright.FrameLocator {
	return redBagOpenFrame{fixture: p}
}

func (p *redBagOpenFixture) Locator(selector string, _ ...playwright.PageLocatorOptions) playwright.Locator {
	return redBagOpenControl{fixture: p, selector: selector}
}

type redBagBaseFrame = playwright.FrameLocator

type redBagOpenFrame struct {
	redBagBaseFrame
	fixture *redBagOpenFixture
}

func (f redBagOpenFrame) Locator(any, ...playwright.FrameLocatorLocatorOptions) playwright.Locator {
	return redBagOpenControl{fixture: f.fixture}
}

type redBagBaseLocator = playwright.Locator

type redBagOpenControl struct {
	redBagBaseLocator
	fixture  *redBagOpenFixture
	selector string
}

func (c redBagOpenControl) Count() (int, error) {
	if c.selector == redBagIconSelector {
		return 1, nil
	}
	return 0, nil
}

func (c redBagOpenControl) IsVisible(...playwright.LocatorIsVisibleOptions) (bool, error) {
	return c.selector == redBagIconSelector || c.fixture.open, nil
}

func (c redBagOpenControl) First() playwright.Locator { return c }

func (c redBagOpenControl) WaitFor(...playwright.LocatorWaitForOptions) error {
	if c.fixture.open {
		return nil
	}
	return errors.New("fixture panel is closed")
}

func (c redBagOpenControl) Click(opts ...playwright.LocatorClickOptions) error {
	options := opts[0]
	c.fixture.clickTimeout = *options.Timeout
	if options.Delay != nil {
		c.fixture.clickDelay = *options.Delay
	}
	if c.fixture.clickTimeout < 3000 {
		return errors.New("fixture icon requires a three-second click budget")
	}
	c.fixture.open = true
	return nil
}

func TestActivityOpenUsesConfiguredClickBudget(t *testing.T) {
	for _, test := range []struct {
		name, kind, status  string
		remaining           time.Duration
		minMS, maxMS, delay float64
	}{
		{"red packet configured timeout", "redBag", "visible", time.Minute, 18500, 19000, 0},
		{"red packet activity deadline", "redBag", "visible", 5 * time.Second, 4500, 5000, 0},
		{"red packet click fails", "redBag", activityIconClickFailed, 2 * time.Second, 1500, 2000, 0},
		{"lottery configured timeout", "lottery", "visible", time.Minute, 18500, 19000, 200},
		{"lottery activity deadline", "lottery", "visible", 5 * time.Second, 4500, 5000, 200},
		{"lottery click fails", "lottery", activityIconClickFailed, 2 * time.Second, 1500, 2000, 200},
	} {
		t.Run(test.name, func(t *testing.T) {
			page := &redBagOpenFixture{}
			got := openTaskActivityPanel(context.Background(), page, page.URL(), test.kind, time.Now().Add(test.remaining), 19)
			if got != test.status || page.clickTimeout < test.minMS || page.clickTimeout > test.maxMS || page.clickDelay != test.delay {
				t.Fatalf("opening status = %q, timeout = %v ms, delay = %v ms; want %q with %v–%v ms and %v ms", got, page.clickTimeout, page.clickDelay, test.status, test.minMS, test.maxMS, test.delay)
			}
		})
	}
}

func TestAssignedRedBagUsesConfiguredPanelTimeout(t *testing.T) {
	page := &redBagOpenFixture{}
	browser := managedBrowser{taskPage: page}
	assignment := taskRoomAssignment{
		Room:                      &taskRoom{WebRID: "12345", RedBagID: "123456789"},
		LotteryFindTimeoutSeconds: 10,
		RedBagFindTimeoutSeconds:  19,
	}
	panel, err := browser.navigateTaskRoom(context.Background(), assignment, time.Now().Add(time.Minute), true)
	if err != nil || panel.Kind != "redBag" || panel.Status != "activityUnconfirmed" || page.clickTimeout < 18500 || page.clickTimeout > 19000 {
		t.Fatalf("manual assignment panel = %+v, err = %v, click timeout = %v ms", panel, err, page.clickTimeout)
	}
}

func TestRedBagDrawRecognizesAccountReceipt(t *testing.T) {
	for _, test := range []struct {
		name, text, status, kind string
		quantity                 int64
	}{
		{"account credit", "7钻已放入账户", "won", "diamond", 7},
		{"alternate account spelling", "恭喜中奖 23 钻\t已放入帐户", "won", "diamond", 23},
		{"nonbreaking spaces", "恭喜中奖\u00a022\u00a0钻\u3000已放入账户", "won", "diamond", 22},
		{"obtain receipt whitespace", "获得\t12\t钻石", "won", "diamond", 12},
		{"bare amount", "7钻", "", "", 0},
		{"nonterminal prefix", "预计7钻已放入账户", "", "", 0},
		{"zero credit", "0钻已放入账户", "", "", 0},
		{"credit out of range", "1000000001钻已放入账户", "", "", 0},
		{"conflicting credits", "7钻已放入账户9钻已放入账户", "", "", 0},
		{"loss", "感谢参与未中奖", "lost", "", 0},
		{"gift has its own receipt", "已抢到2个小心心奖励已放入礼物背包", "won", "gift", 2},
		{"gift with panel context", "礼物红包恭喜中奖已抢到2个小心心奖励已放入礼物背包查看礼物", "won", "gift", 2},
		{"diamond with panel title", "钻石红包恭喜中奖获得7钻", "won", "diamond", 7},
		{"diamond with panel footer", "恭喜中奖获得7钻直播间红包", "won", "diamond", 7},
		{"loss with panel title", "钻石红包感谢参与未中奖", "lost", "", 0},
		{"prediction with panel title", "钻石红包预计7钻已放入账户", "", "", 0},
		{"conflicting labelled gift receipts", "礼物红包已抢到2个小心心奖励已放入礼物背包已抢到3个玫瑰奖励已放入礼物背包查看礼物", "", "", 0},
		{"conflicting gift receipts", "已抢到2个小心心奖励已放入礼物背包已抢到3个玫瑰奖励已放入礼物背包", "", "", 0},
	} {
		t.Run(test.name, func(t *testing.T) {
			got := parseRedBagDrawText(test.text)
			if got.status != test.status {
				t.Fatalf("got status %q, want %q", got.status, test.status)
			}
			if test.status == "won" && (got.prize == nil || got.prize.Kind != test.kind || got.prize.Quantity != test.quantity) {
				t.Fatalf("got prize %+v, want %s quantity %d", got.prize, test.kind, test.quantity)
			}
		})
	}
}
