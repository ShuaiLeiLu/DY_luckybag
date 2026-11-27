package main

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

type feishuTestTransport func(*http.Request) (*http.Response, error)

func (transport feishuTestTransport) RoundTrip(request *http.Request) (*http.Response, error) {
	return transport(request)
}

func TestFeishuNotificationRequiresTheOfficialWebhook(t *testing.T) {
	const valid = "https://open.feishu.cn/open-apis/bot/v2/hook/synthetic-hook"
	for _, address := range []string{
		"http://open.feishu.cn/open-apis/bot/v2/hook/synthetic-hook",
		"https://open.feishu.cn.example/open-apis/bot/v2/hook/synthetic-hook",
		"https://open.feishu.cn@127.0.0.1/open-apis/bot/v2/hook/synthetic-hook",
		"https://127.0.0.1:51130/open-apis/bot/v2/hook/synthetic-hook",
		"https://open.feishu.cn/open-apis/bot/v2/hook/synthetic%2fother",
		valid + "?destination=elsewhere",
		valid + "#fragment",
	} {
		if _, ok := readFeishuWebhook(address); ok {
			t.Errorf("unexpectedly allowed synthetic address %q", address)
		}
	}
	if address, ok := readFeishuWebhook("  " + valid + "  "); !ok || address != valid {
		t.Fatal("valid address did not survive trimming")
	}
}

func TestFeishuNotificationTestUsesTheCurrentInputAndChecksReceipt(t *testing.T) {
	const address = "https://open.feishu.cn/open-apis/bot/v2/hook/synthetic-hook"
	previous := feishuHTTPClient
	t.Cleanup(func() { feishuHTTPClient = previous })
	for _, test := range []struct {
		name, reply     string
		httpCode, want  int
		transportFailed bool
	}{
		{name: "success", reply: `{"code":0}`, httpCode: 200, want: 200},
		{name: "rejected", reply: `{"code":9499}`, httpCode: 200, want: 502},
		{name: "legacy-only", reply: `{"StatusCode":0}`, httpCode: 200, want: 502},
		{name: "malformed", reply: `{"code":0}other`, httpCode: 200, want: 502},
		{name: "http-error", reply: `{"code":0}`, httpCode: 503, want: 502},
		{name: "redirect", httpCode: 307, want: 502},
		{name: "disconnected", transportFailed: true, want: 502},
	} {
		t.Run(test.name, func(t *testing.T) {
			calls := 0
			feishuHTTPClient = &http.Client{
				CheckRedirect: previous.CheckRedirect,
				Transport: feishuTestTransport(func(request *http.Request) (*http.Response, error) {
					calls++
					if request.Method != http.MethodPost || request.URL.String() != address ||
						request.Header.Get("Content-Type") != "application/json" {
						t.Fatalf("unexpected outbound request: %s %s", request.Method, request.URL)
					}
					var payload struct {
						Kind    string            `json:"msg_type"`
						Content map[string]string `json:"content"`
					}
					if err := json.NewDecoder(request.Body).Decode(&payload); err != nil ||
						payload.Kind != "text" || !strings.HasPrefix(payload.Content["text"], "通知测试成功\n发送时间：") {
						t.Fatalf("unexpected test body: %+v, %v", payload, err)
					}
					if test.transportFailed {
						return nil, errors.New("synthetic disconnection")
					}
					return &http.Response{
						StatusCode: test.httpCode, Body: io.NopCloser(strings.NewReader(test.reply)),
						Header: http.Header{"Location": []string{"https://local.invalid/unapproved"}},
					}, nil
				}),
			}
			request := httptest.NewRequest(http.MethodPost, "/api/notifications/feishu/test", nil)
			request = request.WithContext(context.WithValue(request.Context(), bodyKey{}, map[string]any{"feishuWebhook": address}))
			recorder := httptest.NewRecorder()
			notificationFeishuTest(recorder, request)
			if recorder.Code != test.want || calls != 1 {
				t.Fatalf("expected status %d and one request, got %d and %d", test.want, recorder.Code, calls)
			}
			if strings.Contains(recorder.Body.String(), address) {
				t.Fatal("response disclosed the webhook address")
			}
		})
	}
}
