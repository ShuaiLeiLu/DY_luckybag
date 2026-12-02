package main

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"log"
	"net/http"
	"net/url"
	"regexp"
	"strings"
	"time"
)

var feishuHookPath = regexp.MustCompile(`^/open-apis/bot/v2/hook/[A-Za-z0-9_-]{1,512}$`)

var feishuHTTPClient = &http.Client{
	Timeout: 4 * time.Second,
	CheckRedirect: func(*http.Request, []*http.Request) error {
		return http.ErrUseLastResponse
	},
}

func readFeishuWebhook(raw any) (string, bool) {
	address, ok := raw.(string)
	if !ok {
		return "", false
	}
	address = strings.TrimSpace(address)
	if address == "" {
		return "", true
	}
	if len(address) > 2048 {
		return "", false
	}
	u, err := url.Parse(address)
	if err != nil || u.Scheme != "https" || u.User != nil || u.Opaque != "" ||
		u.Host != "open.feishu.cn" || u.RawPath != "" || u.RawQuery != "" || u.ForceQuery ||
		strings.Contains(address, "#") || !feishuHookPath.MatchString(u.Path) {
		return "", false
	}
	return address, true
}

func postFeishuText(ctx context.Context, client *http.Client, address, text string) bool {
	payload, _ := json.Marshal(map[string]any{"msg_type": "text", "content": map[string]string{"text": text}})
	request, err := http.NewRequestWithContext(ctx, http.MethodPost, address, bytes.NewReader(payload))
	if err != nil {
		return false
	}
	request.Header.Set("Content-Type", "application/json")
	result, err := client.Do(request)
	if err != nil {
		return false
	}
	defer result.Body.Close()
	if result.StatusCode < http.StatusOK || result.StatusCode >= http.StatusMultipleChoices {
		return false
	}
	var reply struct {
		Code *int `json:"code"`
	}
	decoder := json.NewDecoder(io.LimitReader(result.Body, 8<<10))
	return decoder.Decode(&reply) == nil && reply.Code != nil && *reply.Code == 0 &&
		decoder.Decode(new(json.RawMessage)) == io.EOF
}

func notificationFeishuTest(w http.ResponseWriter, r *http.Request) {
	address, valid := readFeishuWebhook(body(r)["feishuWebhook"])
	if !valid {
		write(w, response{Code: 400, Message: "请填写有效的飞书机器人 Webhook 地址"})
		return
	}
	if address == "" {
		write(w, response{Code: 400, Message: "请先填写飞书机器人 Webhook 地址"})
		return
	}
	text := "通知测试成功\n发送时间：" + time.Now().In(beijingZone).Format("2006/1/2 15:04:05")
	if !postFeishuText(r.Context(), feishuHTTPClient, address, text) {
		write(w, response{Code: 502, Message: "测试消息发送失败，请检查 Webhook 地址和机器人配置"})
		return
	}
	write(w, response{Code: 200, Data: true})
}

type feishuWinNotification struct {
	kind       string
	windowID   int64
	windowName string
	prize      *liveLotteryPrize
}

var feishuTextLiteral = strings.NewReplacer("<", "＜", ">", "＞")

func (win feishuWinNotification) text() string {
	activity := "福袋"
	if win.kind == "redBag" {
		activity = "红包"
	}
	window := fmt.Sprintf("窗口编号 %d", win.windowID)
	if win.windowName != "" {
		window = fmt.Sprintf("%s（编号 %d）", feishuTextLiteral.Replace(win.windowName), win.windowID)
	}
	item, quantity := "未知奖品", int64(0)
	if win.prize != nil {
		item, quantity = feishuTextLiteral.Replace(win.prize.Name), win.prize.Quantity
	}
	return fmt.Sprintf("%s中奖通知\n窗口：%s\n奖品：%s × %d", activity, window, item, quantity)
}

func (s *server) notifyFeishuWin(username string, win feishuWinNotification) {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	settings, err := s.readNotificationSettings(ctx, username)
	if err != nil || !((win.kind == "lottery" && settings.NotifyLottery) ||
		(win.kind == "redBag" && settings.NotifyRedBag)) {
		return
	}
	address, valid := readFeishuWebhook(settings.FeishuWebhook)
	if valid && address != "" && !postFeishuText(ctx, feishuHTTPClient, address, win.text()) {
		log.Printf("Feishu winning notification failed for window %d", win.windowID)
	}
}
