package main

import (
	"context"
	"net/http"
	"net/url"
	"testing"

	"github.com/mxschmitt/playwright-go"
)

func TestTaskStartupAccountUsesVerifiedIdentity(t *testing.T) {
	const legacyUnknown = `{"status_code":10001}`
	const modernSignedIn = `{"status_code":0,"data":{"id_str":"39123","is_anonymous":false}}`
	for _, test := range []struct {
		name, legacy, modern, want string
		legacyHTTP, requests       int
	}{
		{"legacy signed in", `{"status_code":0,"user":{"id_str":"7"}}`, "", "online", http.StatusOK, 1},
		{"modern signed in", legacyUnknown, modernSignedIn, "online", http.StatusOK, 2},
		{"modern anonymous", legacyUnknown, `{"status_code":0,"data":{"is_anonymous":true}}`, "offline", http.StatusOK, 2},
		{"unconfirmed identity", legacyUnknown, `{"status_code":0,"data":{"is_anonymous":false}}`, "", http.StatusOK, 2},
		{"original malformed profile", `{"user":{"id_str":"7"}}`, legacyUnknown, "offline", http.StatusOK, 2},
		{"legacy document instead of JSON", `<html></html>`, modernSignedIn, "", http.StatusOK, 1},
		{"legacy access refused", `{}`, modernSignedIn, "", http.StatusForbidden, 1},
		{"legacy rate limit", `{}`, modernSignedIn, "", http.StatusTooManyRequests, 1},
	} {
		t.Run(test.name, func(t *testing.T) {
			var requests int
			request := collectionDetailTestClient{get: func(endpoint string, _ ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
				requests++
				address, err := url.Parse(endpoint)
				if err != nil || address.Scheme != "https" || address.Host != "live.douyin.com" {
					t.Fatalf("unexpected account endpoint %q", endpoint)
				}
				if requests == 1 {
					if address.Path != liveAccountProfilePath || address.RawQuery != "" {
						t.Fatalf("first request did not match the original startup lookup: %q", endpoint)
					}
					return collectionDetailTestResponse{status: test.legacyHTTP, body: test.legacy}, nil
				}
				if address.Path != liveSelfAccountPath || address.Query().Get("aid") != "6383" {
					t.Fatalf("unexpected compatible lookup %q", endpoint)
				}
				return collectionDetailTestResponse{status: http.StatusOK, body: test.modern}, nil
			}}
			if status := readTaskStartupAccount(context.Background(), request); status != test.want || requests != test.requests {
				t.Fatalf("got account state %q with %d requests, want %q with %d", status, requests, test.want, test.requests)
			}
		})
	}

	canceled, cancel := context.WithCancel(context.Background())
	cancel()
	if status := readTaskStartupAccount(canceled, collectionDetailTestClient{}); status != "" {
		t.Fatalf("a canceled lookup reported state %q", status)
	}
}
