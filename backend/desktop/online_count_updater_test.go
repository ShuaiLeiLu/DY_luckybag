package main

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func TestParseOnlineDisplayValue(t *testing.T) {
	tests := []struct {
		raw  string
		want int64
		ok   bool
	}{
		{`128`, 128, true},
		{`"128"`, 128, true},
		{`"1,234"`, 1234, true},
		{`"1.2万"`, 12000, true},
		{`"3.4w"`, 34000, true},
		{`"10万+"`, 100000, true},
		{`"1.2亿"`, 120000000, true},
		{`128.9`, 129, true},
		{`"1.5"`, 2, true},
		{`"1.23456万"`, 12346, true},
		{`"1 .2 万+"`, 12000, true},
		{`"3.4W"`, 34000, true},
		{`"1e3"`, 0, false},
		{`"1.2e2w"`, 0, false},
		{`".5"`, 0, false},
		{`"1."`, 0, false},
		{`"-0"`, 0, false},
		{`""`, 0, false},
		{`"abc"`, 0, false},
		{`false`, 0, false},
	}
	for _, test := range tests {
		got, ok := parseOnlineDisplayValue(json.RawMessage(test.raw))
		if got != test.want || ok != test.ok {
			t.Errorf("parseOnlineDisplayValue(%s) = (%d, %v), want (%d, %v)", test.raw, got, ok, test.want, test.ok)
		}
	}
}

func TestOnlineCountUpdaterFetchOneUsesOriginalRequestAndConditions(t *testing.T) {
	var request *http.Request
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		request = r.Clone(r.Context())
		_, _ = w.Write([]byte(`{"status_code":"0","data":{"data":[{"status":"2","room_view_stats":{"display_value":"1.2万"}}]}}`))
	}))
	defer server.Close()
	updater := &onlineCountUpdater{client: server.Client(), enterURL: server.URL + "/enter"}
	sample, err := updater.fetchOne(context.Background(), "web-1", "ttwid-test")
	if err != nil || sample == nil || sample.WebRID != "web-1" || sample.OnlineTotal != 12000 {
		t.Fatalf("fetchOne() = %+v, %v", sample, err)
	}
	if request.Method != http.MethodGet || request.URL.Path != "/enter" {
		t.Fatalf("request = %s %s", request.Method, request.URL.Path)
	}
	if request.URL.Query().Get("aid") != "6383" || request.URL.Query().Get("web_rid") != "web-1" {
		t.Fatalf("query = %v", request.URL.Query())
	}
	if request.Header.Get("Cookie") != "ttwid=ttwid-test" ||
		!strings.Contains(request.Header.Get("User-Agent"), "Chrome/143.0.0.0") ||
		request.Header.Get("Referer") != "https://live.douyin.com/" {
		t.Fatalf("headers = %#v", request.Header)
	}
}

func TestOnlineCountUpdaterRejectsHiddenAndInvalidSamples(t *testing.T) {
	for _, body := range []string{
		`{"status_code":0,"data":{"data":[{"status":2,"room_view_stats":{"is_hidden":true,"display_value":"12"}}]}}`,
		`{"status_code":1,"data":{"data":[{"status":2,"room_view_stats":{"display_value":"12"}}]}}`,
		`{"status_code":0,"data":{"data":[{"status":3,"room_view_stats":{"display_value":"12"}}]}}`,
		`{"status_code":0,"data":{"data":[]}}`,
		`{"status_code":0,"data":{"data":[{"status":2,"room_view_stats":{"display_value":"abc"}}]}}`,
		`{"status_code":0,"data":{"data":[{"status":2,"room_view_stats":{"display_value":128}}]}}unexpected`,
		`{"status_code":0,"data":{"data":[{"status":2,"room_view_stats":{"display_value":128}}]}}{}`,
	} {
		server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			_, _ = w.Write([]byte(body))
		}))
		updater := &onlineCountUpdater{client: server.Client(), enterURL: server.URL}
		sample, err := updater.fetchOne(context.Background(), "web-1", "ttwid")
		server.Close()
		if err != nil || sample != nil {
			t.Errorf("body %s => sample=%+v err=%v", body, sample, err)
		}
	}
}

func TestOnlineCountUpdaterTickReportsSamples(t *testing.T) {
	var reported atomic.Bool
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/v2/client-config":
			_, _ = w.Write([]byte(`{"code":200,"data":{"onlineRefresh":{"enabled":true,"concurrency":"4"}}}`))
		case "/api/v2/live-room/online/targets":
			_, _ = w.Write([]byte(`{"code":200,"data":{"webRids":["web-1"]}}`))
		case "/ttwid":
			w.Header().Add("Set-Cookie", "ttwid=ttwid-test; Path=/")
			_, _ = w.Write([]byte(`ok`))
		case "/enter":
			_, _ = w.Write([]byte(`{"status_code":0,"data":{"data":[{"status":2,"room_view_stats":{"display_value":128.9}}]}}`))
		case "/api/v2/live-room/online/report":
			var body struct {
				Items []onlineCountSample `json:"items"`
			}
			if json.NewDecoder(r.Body).Decode(&body) == nil && len(body.Items) == 1 && body.Items[0].OnlineTotal == 129 {
				reported.Store(true)
			}
			_, _ = w.Write([]byte(`{"code":200}`))
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()
	updater := &onlineCountUpdater{
		client: server.Client(), apiBase: server.URL, enterURL: server.URL + "/enter", ttwidURL: server.URL + "/ttwid",
		token: func() string { return "token" }, enabled: true, concurrency: 2,
	}
	updater.tick(context.Background())
	if !reported.Load() {
		t.Fatal("tick did not report the fetched online count")
	}
	if updater.concurrency != 4 {
		t.Fatalf("concurrency = %d, want 4 from the original string configuration", updater.concurrency)
	}
	if updater.stats.Targets != 1 || updater.stats.Fetched != 1 || updater.stats.Reported != 1 || updater.stats.Failed != 0 {
		t.Fatalf("stats = %+v", updater.stats)
	}
}

func TestOnlineCountUpdaterRetriesEmptyBatchOnce(t *testing.T) {
	for _, recoverOnRetry := range []bool{false, true} {
		var registrations, lookups, reports atomic.Int32
		server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			switch r.URL.Path {
			case "/api/v2/client-config":
				_, _ = w.Write([]byte(`{"code":200}`))
			case "/api/v2/live-room/online/targets":
				_, _ = w.Write([]byte(`{"code":200,"data":{"webRids":["web-1"]}}`))
			case "/ttwid":
				value := "old"
				if registrations.Add(1) == 2 {
					value = "fresh"
				}
				http.SetCookie(w, &http.Cookie{Name: "ttwid", Value: value})
			case "/enter":
				lookups.Add(1)
				if recoverOnRetry && r.Header.Get("Cookie") == "ttwid=fresh" {
					_, _ = w.Write([]byte(`{"status_code":0,"data":{"data":[{"status":2,"room_view_stats":{"display_value":0}}]}}`))
				}
			case "/api/v2/live-room/online/report":
				reports.Add(1)
				_, _ = w.Write([]byte(`{"code":200}`))
			default:
				http.NotFound(w, r)
			}
		}))
		updater := &onlineCountUpdater{
			client: server.Client(), apiBase: server.URL, enterURL: server.URL + "/enter", ttwidURL: server.URL + "/ttwid",
			token: func() string { return "token" }, enabled: true, concurrency: 2,
			stats: onlineCountStats{Fetched: 4, Reported: 3, Failed: 1},
		}
		updater.tick(context.Background())
		server.Close()
		wantReports := int32(0)
		if recoverOnRetry {
			wantReports = 1
		}
		if registrations.Load() != 2 || lookups.Load() != 2 || reports.Load() != wantReports {
			t.Fatalf("recover=%t: registrations=%d, lookups=%d, reports=%d", recoverOnRetry, registrations.Load(), lookups.Load(), reports.Load())
		}
		if updater.stats.Failed != 0 || updater.stats.Reported != int(wantReports) {
			t.Fatalf("recover=%t: stats = %+v", recoverOnRetry, updater.stats)
		}
	}
}

func TestStaleCollectionFinishLeavesNewUpdaterRunning(t *testing.T) {
	workspace := newWorkspace()
	active := &lotteryCollectionJob{state: lotteryCollectionState{Status: "running"}}
	workspace.collection = active
	workspace.onlineCount.start()
	t.Cleanup(func() { workspace.onlineCount.stop() })

	stale := &lotteryCollectionJob{state: lotteryCollectionState{Status: "running"}}
	workspace.finishLotteryCollection(context.Background(), stale, "", errors.New("previous collector closed"))
	if workspace.onlineCount.start() {
		t.Fatal("the previous collection stopped the current updater")
	}
	workspace.finishLotteryCollection(context.Background(), active, "", nil)
	if workspace.onlineCount.stop() {
		t.Fatal("the current collection left its updater running")
	}
}

func TestOnlineCountUpdaterStartDoesNotTickImmediately(t *testing.T) {
	updater := &onlineCountUpdater{enabled: true, concurrency: 10, token: func() string { return "token" }}
	if !updater.start() {
		t.Fatal("first start returned false")
	}
	time.Sleep(20 * time.Millisecond)
	if updater.stats.Rounds != 0 {
		t.Fatal("start performed an immediate tick")
	}
	if !updater.stop() || updater.stop() {
		t.Fatal("stop did not follow the original idempotent contract")
	}
}
