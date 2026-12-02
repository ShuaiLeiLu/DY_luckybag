package main

import (
	"fmt"
	"strings"
	"testing"

	"github.com/mxschmitt/playwright-go"
)

func TestTaskVideoPauseReleasesReplacedPlayers(t *testing.T) {
	chromium := launchIsolatedChromium(t)
	isolated, err := chromium.NewContext(playwright.BrowserNewContextOptions{ServiceWorkers: playwright.ServiceWorkerPolicyBlock})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = isolated.Close() })
	destination := liveHome + "12345"
	const html = `<!doctype html><div id="player"></div><canvas id="danmu" width="640" height="360"></canvas><div data-e2e="quality-selector"><div><span>HD</span></div><div id="low-q" onclick="window.lowQualityClicks=(window.lowQualityClicks||0)+1;this.firstChild.style.background='rgb(1, 2, 3)'"><span>SD</span></div></div><div data-e2e="hour-rank-entrance"></div><div class="Le05kxO_ WDEuOF0B"></div><div id="GiftTrayLayout"></div><div id="TipsLayout"></div>
		<script>
		window.originalPlay = function () { return Promise.resolve('started'); };
		window.replacePlayer = () => {
			const player = document.querySelector('#player');
			window.lastRemoved = player.querySelector('video');
			const video = document.createElement('video');
			let paused = false;
			Object.defineProperty(video, 'paused', { get: () => paused });
			video.pause = () => { paused = true; };
			video.play = originalPlay;
			player.replaceChildren(video);
		};
		replacePlayer();
		</script>`
	if err := isolated.Route("**/*", func(route playwright.Route) {
		if route.Request().URL() != destination {
			_ = route.Abort()
			return
		}
		_ = route.Fulfill(playwright.RouteFulfillOptions{ContentType: playwright.String("text/html"), Body: html})
	}); err != nil {
		t.Fatal(err)
	}
	page, err := isolated.NewPage()
	if err != nil {
		t.Fatal(err)
	}
	if err := page.Clock().Install(); err != nil {
		t.Fatal(err)
	}
	if _, err := page.Goto(destination); err != nil {
		t.Fatal(err)
	}
	configureTaskVideoPlayback(page, destination, true)
	for range 32 {
		if _, err := page.Evaluate(`() => replacePlayer()`); err != nil {
			t.Fatal(err)
		}
		if err := page.Clock().RunFor(1000); err != nil {
			t.Fatal(err)
		}
	}
	values, err := page.Evaluate(`async () => {
		const video = document.querySelector('video');
		const canvas = document.querySelector('#danmu');
		return [window.__zhisuanLocalPausedPlayback.size, video.paused, video.muted, await video.play() === undefined,
			lastRemoved.play === originalPlay, lastRemoved.muted,
			!!document.querySelector('div[data-e2e="hour-rank-entrance"], .Le05kxO_.WDEuOF0B, #GiftTrayLayout, #TipsLayout'),
			canvas.width, canvas.height, canvas.style.display, window.lowQualityClicks];
	}`)
	if err != nil || fmt.Sprint(values) != "[1 true true true true false false 1 1 none 1]" {
		t.Fatalf("low-power room state = %v, err = %v", values, err)
	}
	configureTaskVideoPlayback(page, destination, false)
	values, err = page.Evaluate(`async () => {
		const video = document.querySelector('video');
		const canvas = document.querySelector('#danmu');
		return [await video.play(), video.muted, !!window.__zhisuanLocalPauseVideoTimer, !!window.__zhisuanLocalPausedPlayback,
			canvas.width, canvas.height, canvas.style.display];
	}`)
	if err != nil || fmt.Sprint(values) != "[started false false false 640 360 ]" {
		t.Fatalf("player/canvas after disabling pause = %v, err = %v", values, err)
	}
}

func TestLotterySecondInspectReadsSeparatedCounts(t *testing.T) {
	minimum := 0.2
	for _, body := range []string{
		"00:20\n100人已参加\n10个福袋",
		"00:20\n100\u00a0人已参加\n10\u3000个福袋",
		"00:20\n100\n人已参加\n10\n个福袋",
	} {
		stats := readLotteryPanelStats(body)
		if stats.Participants == nil || *stats.Participants != 100 || stats.BagCount == nil || *stats.BagCount != 10 ||
			!belowLotterySecondInspectMinimum(stats, &minimum) {
			t.Fatalf("did not reject 10 bags for 100 participants in %q", body)
		}
	}
}

func TestBrowserLotteryDrawTime(t *testing.T) {
	const id = "9400111122223333"
	const seconds = 1795614519
	tests := []struct {
		name, input string
		valid       bool
	}{
		{"JSON number", "1795614519", true},
		{"decimal string", `"1795614519"`, true},
		{"invalid string", `"1795614519wrong"`, false},
		{"fractional seconds", "1795614519.5", false},
		{"zero", `"0"`, false},
		{"null", "null", false},
		{"overflow", `"9223372036854775808"`, false},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			info := decodeBrowserLottery([]byte(fmt.Sprintf(`{"lottery_id_str":%q,"draw_time":%s}`, id, tt.input)))
			if !tt.valid {
				if info != nil {
					t.Fatalf("accepted invalid draw time %s", tt.input)
				}
				return
			}
			if info == nil || info.DrawTime != seconds || info.ID != id {
				t.Fatalf("invalid lottery record: %+v", info)
			}
		})
	}
}

func TestBrowserLotteryActivityID(t *testing.T) {
	for _, sample := range []struct {
		name, raw, want string
	}{
		{"original numeric field", "8400111122223333", "8400111122223333"},
		{"large integer without rounding", "9400111122223333", "9400111122223333"},
		{"same ID as a string", `"9400111122223333"`, "9400111122223333"},
		{"string keeps leading zeroes", `"009400111122223333"`, "009400111122223333"},
		{"legacy string at the local character limit", fmt.Sprintf("%q", strings.Repeat("袋", 120)), strings.Repeat("袋", 120)},
		{"missing field", "", ""},
		{"null", "null", ""},
		{"empty", `""`, ""},
		{"surrounding whitespace", `" 8400111122223333"`, ""},
		{"string identifier containing NUL", `"8400111\u000012223333"`, ""},
		{"string identifier over the local character limit", fmt.Sprintf("%q", strings.Repeat("袋", 121)), ""},
		{"scientific notation", "8.400111122223333e15", ""},
		{"fractional number", "8400111122223333.5", ""},
		{"negative number", "-8400111122223333", ""},
		{"zero number", "0", ""},
		{"boolean", "true", ""},
	} {
		t.Run(sample.name, func(t *testing.T) {
			fields := `"draw_time":1795614519,"lottery_id":8400111122223333`
			if sample.raw != "" {
				fields += `,"lottery_id_str":` + sample.raw
			}
			got := decodeBrowserLottery([]byte("{" + fields + "}"))
			if sample.want == "" {
				if got != nil {
					t.Fatalf("accepted invalid identifier as %q", got.ID)
				}
				return
			}
			if got == nil || got.ID != sample.want {
				t.Fatalf("decoded identifier %+v, want %q", got, sample.want)
			}
		})
	}
}
