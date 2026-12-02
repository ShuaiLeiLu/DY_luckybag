package main

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/mxschmitt/playwright-go"
)

func TestManualAssignmentActivityPanel(t *testing.T) {
	chromium := launchIsolatedChromium(t)

	const webRID, roomID = "12345", "100000000012345"
	const assignedID, otherID = "100000000000000001", "100000000000000002"
	expires := time.Now().Truncate(time.Second).Add(90 * time.Second)
	lotteryReply := func(end int64) string {
		return fmt.Sprintf(`{"status_code":0,"data":{"lottery_info":{"lottery_id_str":%q,"draw_time":%d,"conditions":[{"type":3}]}}}`, assignedID, end)
	}
	packet := func(id string) string {
		return fmt.Sprintf(`{"box_id_str":%q,"send_time":%d,"delay_time":30}`, id, expires.Add(-30*time.Second).UnixMilli())
	}
	for _, test := range []struct {
		name, kind, details, wantStatus, wantID string
		delayMS                                 int
		missingRoomID                           bool
	}{
		{"lottery icon takes three seconds", "lottery", lotteryReply(expires.Unix()), "visible", assignedID, 3200, false},
		{"lottery number reused with another draw time", "lottery", lotteryReply(expires.Unix() + 30), "activityChanged", assignedID, 0, false},
		{"lottery panel without details", "lottery", `{"status_code":0,"data":{"lottery_info":null}}`, "activityUnconfirmed", "", 0, false},
		{"lottery assignment missing the internal room number", "lottery", lotteryReply(expires.Unix()), "activityUnconfirmed", "", 0, true},
		{"only the assigned red packet", "redBag", `{"status_code":0,"data":[` + packet(assignedID) + `]}`, "visible", assignedID, 0, false},
		{"different red packet in the same room", "redBag", `{"status_code":0,"data":[` + packet(otherID) + `]}`, "activityUnconfirmed", "", 0, false},
		{"two red packets in the same room", "redBag", `{"status_code":0,"data":[` + packet(assignedID) + `,` + packet(otherID) + `]}`, "activityUnconfirmed", "", 0, false},
		{"red packet assignment missing the internal room number", "redBag", `{"status_code":0,"data":[` + packet(assignedID) + `]}`, "activityUnconfirmed", "", 0, true},
	} {
		t.Run(test.name, func(t *testing.T) {
			isolated, err := chromium.NewContext(playwright.BrowserNewContextOptions{ServiceWorkers: playwright.ServiceWorkerPolicyBlock})
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() { _ = isolated.Close() })
			page, err := isolated.NewPage()
			if err != nil {
				t.Fatal(err)
			}
			room := &taskRoom{WebRID: webRID, RoomID: roomID, LotteryID: assignedID, EndTime: expires.Unix()}
			if test.missingRoomID {
				room.RoomID = ""
			}
			detailPath, iconClass := lotteryDetailsPath, "dVxrjT_h"
			panel := `<section id="lottery_close_cotainer" hidden><div>00:45</div><button onclick="window.testClaims++">参与福袋</button></section>`
			if test.kind == "redBag" {
				room.LotteryID, room.RedBagID = "", assignedID
				detailPath, iconClass = redBagDetailsPath, "redpacket-short-touch"
				panel = `<section id="short_touch_land_redpacket_land" hidden><iframe srcdoc='<div class="scale_container"><button onclick="parent.testClaims++">抢</button></div>'></iframe></section>`
			}
			detailURL := strings.TrimSuffix(liveHome, "/") + detailPath + "?room_id=" + roomID
			html := fmt.Sprintf(`<!doctype html><meta charset="utf-8"><button id="activity" class=%q hidden>活动</button>%s
				<script>
				window.testClaims = 0;
				document.querySelector('#activity').onclick = () => document.querySelector('section').hidden = false;
				fetch(%q).then(r => r.json()).then(() => setTimeout(() => document.querySelector('#activity').hidden = false, %d));
				</script>`, iconClass, panel, detailURL, test.delayMS)
			if err := isolated.Route("**/*", func(route playwright.Route) {
				var contentType, body string
				switch route.Request().URL() {
				case liveHome + webRID:
					contentType, body = "text/html; charset=utf-8", html
				case detailURL:
					contentType, body = "application/json", test.details
				default:
					_ = route.Abort()
					return
				}
				_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String(contentType), Body: body})
			}); err != nil {
				t.Fatal(err)
			}
			browser := managedBrowser{taskPage: page}
			assignment := taskRoomAssignment{Room: room, RoomLoadTimeoutSeconds: 8, LotteryFindTimeoutSeconds: 8, RedBagFindTimeoutSeconds: 8}
			result, err := browser.navigateTaskRoom(context.Background(), assignment, expires, true)
			if err != nil || result.Kind != test.kind || result.Status != test.wantStatus || result.ActivityID != test.wantID {
				t.Fatalf("panel = %+v, err = %v; want status %q and ID %q", result, err, test.wantStatus, test.wantID)
			}
			claims, err := page.Evaluate(`window.testClaims`)
			if err != nil || fmt.Sprint(claims) != "0" {
				t.Fatalf("read-only assignment clicked a participation control: %v, %v", claims, err)
			}
		})
	}
}

func TestRedBagPanelOpenKeepsSeparateFindAndClickDeadlines(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	const webRID, roomID, redBagID = "12345", "100000000012345", "100000000000000002"
	destination := liveHome + webRID
	const html = `<!doctype html><meta charset="utf-8">
		<style>#cover { position: fixed; inset: 0; z-index: 999; }</style>
		<button class="redpacket-short-touch" onclick="window.iconClicks++; document.querySelector('section').hidden=false">红包</button>
		<div id="cover"></div>
		<section id="short_touch_land_redpacket_land" hidden><iframe srcdoc='<div class="scale_container">测试红包面板</div>'></iframe></section>
		<script>window.iconClicks = 0;</script>`
	for _, name := range []string{"icon remains covered", "icon becomes clickable after the find deadline"} {
		t.Run(name, func(t *testing.T) {
			isolated, err := chromium.NewContext(playwright.BrowserNewContextOptions{ServiceWorkers: playwright.ServiceWorkerPolicyBlock})
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() { _ = isolated.Close() })
			if err := isolated.Route("**/*", func(route playwright.Route) {
				if route.Request().URL() != destination {
					_ = route.Abort()
					return
				}
				_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("text/html; charset=utf-8"), Body: html})
			}); err != nil {
				t.Fatal(err)
			}
			page, err := isolated.NewPage()
			if err != nil {
				t.Fatal(err)
			}
			ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
			defer cancel()
			expires := time.Now().Add(30 * time.Second)
			wantClicks := "0"
			if name == "icon remains covered" {
				room := taskRoom{WebRID: webRID, RoomID: roomID, RedBagID: redBagID, EndTime: expires.Unix(), redBagFindTimeoutSeconds: 1}
				outcome := runBrowserRedBag(ctx, page, room, 5, func(stage string, _ browserTaskPreparation) apiResponse {
					t.Fatalf("covered icon must not advance the task to %s", stage)
					return apiResponse{}
				})
				if outcome.status != "skip" || !outcome.reportMatchMessage || outcome.message != "点击红包失败，更换直播间" {
					t.Fatalf("covered icon outcome = %+v", outcome)
				}
			} else {
				if _, err := page.Goto(destination); err != nil {
					t.Fatal(err)
				}
				if _, err := page.Evaluate(`() => {
					const icon = document.querySelector('button');
					icon.hidden = true;
					setTimeout(() => { icon.hidden = false; }, 550);
					setTimeout(() => document.querySelector('#cover').remove(), 1250);
				}`); err != nil {
					t.Fatal(err)
				}
				if status := openTaskActivityPanel(ctx, page, destination, "redBag", expires, 1); status != "visible" {
					t.Fatalf("panel status = %q after cover was lifted", status)
				}
				wantClicks = "1"
			}
			if clicks, err := page.Evaluate(`window.iconClicks`); err != nil || fmt.Sprint(clicks) != wantClicks {
				t.Fatalf("icon clicks = %v, want %s, err = %v", clicks, wantClicks, err)
			}
		})
	}
}

func launchIsolatedChromium(t *testing.T) playwright.Browser {
	t.Helper()
	runtime := os.Getenv("ZHISUAN_TEST_PLAYWRIGHT_ROOT")
	if runtime == "" {
		t.Skip("set ZHISUAN_TEST_PLAYWRIGHT_ROOT to the packaged Playwright runtime")
	}
	pw, err := playwright.Run(&playwright.RunOptions{DriverDirectory: filepath.Join(runtime, "driver"), SkipInstallBrowsers: true})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = pw.Stop() })
	chromium, err := pw.Chromium.Launch(playwright.BrowserTypeLaunchOptions{
		Headless:       playwright.Bool(true),
		Args:           chromiumBackgroundArgs,
		ExecutablePath: playwright.String(filepath.Join(runtime, "browsers", "chromium-1228", "chrome-win64", "chrome.exe")),
	})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = chromium.Close() })
	return chromium
}
