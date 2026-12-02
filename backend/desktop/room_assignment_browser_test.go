package main

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/mxschmitt/playwright-go"
)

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
