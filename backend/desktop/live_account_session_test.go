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
			if profile := readTaskStartupAccount(context.Background(), request); profile.status != test.want || profile.mutedDays != 0 || requests != test.requests {
				t.Fatalf("got account state %+v with %d requests, want %q with %d", profile, requests, test.want, test.requests)
			}
		})
	}

	canceled, cancel := context.WithCancel(context.Background())
	cancel()
	if profile := readTaskStartupAccount(canceled, collectionDetailTestClient{}); profile != (liveTaskProfile{}) {
		t.Fatalf("a canceled lookup reported state %+v", profile)
	}
}

func TestTaskStartupAccountReadsOriginalMuteDuration(t *testing.T) {
	for _, test := range []struct {
		name, status, banInfo string
		want                  liveTaskProfile
	}{
		{"1095 days", `0`, `"{\"communication_ban\":94608000}"`, liveTaskProfile{"online", 1095}},
		{"short nonzero duration", `0`, `"{\"communication_ban\":1}"`, liveTaskProfile{"online", 1.0 / 86400}},
		{"duration is not rounded", `0`, `"{\"communication_ban\":94608001}"`, liveTaskProfile{"online", 94608001.0 / 86400}},
		{"duration numeric string", `0`, `"{\"communication_ban\":\"94608000\"}"`, liveTaskProfile{"online", 1095}},
		{"zero is not muted", `0`, `"{\"communication_ban\":0}"`, liveTaskProfile{"online", 0}},
		{"non-finite is not muted", `0`, `"{\"communication_ban\":\"Infinity\"}"`, liveTaskProfile{"online", 0}},
		{"ban info requires a JSON string", `0`, `{"communication_ban":94608000}`, liveTaskProfile{"online", 0}},
		{"status code 1095 is not a duration", `1095`, `"{\"communication_ban\":94608000}"`, liveTaskProfile{"offline", 0}},
	} {
		t.Run(test.name, func(t *testing.T) {
			request := collectionDetailTestClient{get: func(endpoint string, _ ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
				body := `{"status_code":10001}`
				if endpoint == liveHome+"aweme/v1/web/user/profile/self/" {
					body = `{"status_code":` + test.status + `,"user":{"user_ban_info":` + test.banInfo + `}}`
				}
				return collectionDetailTestResponse{status: http.StatusOK, body: body}, nil
			}}
			if got := readTaskStartupAccount(context.Background(), request); got != test.want {
				t.Fatalf("got profile %+v, want %+v", got, test.want)
			}
		})
	}
}
