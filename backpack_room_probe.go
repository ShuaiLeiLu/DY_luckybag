package main

import (
	"context"
	"encoding/json"
	"errors"
	"regexp"
	"strings"
	"time"

	"github.com/mxschmitt/playwright-go"
)

type backpackRoomInfo struct {
	URL           string `json:"url"`
	RoomID        string `json:"roomId"`
	WebRID        string `json:"webRid"`
	RoomTitle     string `json:"roomTitle"`
	AnchorName    string `json:"anchorName"`
	AnchorHomeURL string `json:"anchorHomeUrl"`
	AnchorAvatar  string `json:"anchorAvatar"`
	Source        string `json:"source"`
}

var backpackAnchorTitle = regexp.MustCompile(`^(.+?)(正在直播|的直播间|直播间| - 抖音|－抖音)`)
var errBackpackWindowBusy = errors.New("account window has an active live task")

func (workspace *Workspace) ProbeBackpackRoom(ctx context.Context, windowID int64, input string, closeAfterRun bool) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	input = strings.TrimSpace(input)
	destination, valid := officialLiveURL(input)
	if !valid || destination == liveHome || !strings.HasPrefix(input, "https://") {
		return apiResponse{Code: 400, Message: "请填写有效的抖音直播间地址，例如 https://live.douyin.com/123456"}
	}
	return workspace.probeOwnedBackpackRoom(ctx, directory, token, windowID, input, strings.TrimPrefix(destination, liveHome), closeAfterRun)
}

func (workspace *Workspace) probeOwnedBackpackRoom(ctx context.Context, directory, token string, windowID int64, destination, webRID string, closeAfterRun bool) apiResponse {
	var info backpackRoomInfo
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
	var message string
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
			info, err = probeBackpackRoomPage(ctx, page, destination, webRID, checkWindow)
		}
		if closeAfterRun && checkWindow() == nil {
			if closeErr := profile.closeBrowser(); closeErr != nil && err == nil {
				message = "已取得直播间资料，窗口关闭失败"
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
	data, _ := json.Marshal(info)
	return apiResponse{Code: 200, Message: message, Data: data}
}

func probeBackpackRoomPage(ctx context.Context, page playwright.Page, destination, webRID string, check func() error) (backpackRoomInfo, error) {
	info := backpackRoomInfo{URL: destination, WebRID: webRID}
	frame := page.MainFrame()
	started := float64(time.Now().UnixMilli())
	entries := make(chan playwright.Request, 1)
	onEntry := func(request playwright.Request) {
		target := liveRoomResponseURL(request, frame, started)
		if target == nil || target.Path != roomEntryPath {
			return
		}
		if ids := target.Query()["web_rid"]; len(ids) == 1 && ids[0] == webRID {
			select {
			case entries <- request:
			default:
			}
		}
	}
	page.OnRequestFinished(onEntry)
	defer page.RemoveListener("requestfinished", onEntry)
	wait := time.NewTimer(15 * time.Second)
	defer wait.Stop()
	if err := navigatePlaywrightPage(page, destination, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateDomcontentloaded, Timeout: playwright.Float(60_000),
	}); err != nil {
		return info, err
	}
	inRoom := func() bool {
		current, ok := officialLiveURL(page.URL())
		return ok && current == liveHome+webRID
	}
	if !inRoom() {
		return info, errPlaywrightPage
	}
	var entry playwright.Request
	select {
	case entry = <-entries:
	default:
		select {
		case entry = <-entries:
		case <-wait.C:
		case <-ctx.Done():
			return info, errBrowserSessionChanged
		}
	}
	if err := check(); err != nil {
		return info, err
	}
	if !inRoom() {
		return info, errPlaywrightPage
	}
	var reply struct {
		Data struct {
			EnterRoomID string `json:"enter_room_id"`
			Rooms       []struct {
				ID    string `json:"id_str"`
				Title string `json:"title"`
				Owner struct {
					Name   string `json:"nickname"`
					SecUID string `json:"sec_uid"`
					Avatar struct {
						URLs []string `json:"url_list"`
					} `json:"avatar_thumb"`
				} `json:"owner"`
			} `json:"data"`
		} `json:"data"`
	}
	if readBrowserResponse(entry, &reply) && len(reply.Data.Rooms) != 0 {
		room := reply.Data.Rooms[0]
		info.RoomID, info.RoomTitle, info.AnchorName = room.ID, room.Title, room.Owner.Name
		if info.RoomID == "" {
			info.RoomID = reply.Data.EnterRoomID
		}
		if room.Owner.SecUID != "" {
			info.AnchorHomeURL = "https://www.douyin.com/user/" + room.Owner.SecUID
		}
		if len(room.Owner.Avatar.URLs) != 0 {
			info.AnchorAvatar = room.Owner.Avatar.URLs[0]
		}
		if info.RoomID != "" {
			info.Source = "enter_api"
		}
	}
	if info.RoomTitle == "" || info.AnchorName == "" {
		title, _ := page.Title()
		if info.RoomTitle == "" {
			info.RoomTitle = title
			if info.Source == "" {
				info.Source = "title"
			}
		}
		if info.AnchorName == "" {
			if parts := backpackAnchorTitle.FindStringSubmatch(info.RoomTitle); parts != nil {
				info.AnchorName = strings.TrimSpace(parts[1])
			}
		}
	}
	if err := check(); err != nil {
		return info, err
	}
	return info, nil
}
