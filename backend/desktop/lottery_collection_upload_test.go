package main

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"slices"
	"strings"
	"testing"
	"time"
)

func TestCollectionUploadKeepsInFlightRoomIdentity(t *testing.T) {
	const minimumEnd int64 = 100
	queue := &collectionUploadQueue{ready: make(chan struct{}, 1)}
	original := collectedBrowserLottery{LotteryID: "1001", WebRID: "2001", EndTime: 160}
	queue.add(browserActivities{Lotteries: []collectedBrowserLottery{original}})
	inFlight := queue.snapshot(minimumEnd)

	queue.add(browserActivities{
		Lotteries: []collectedBrowserLottery{
			{LotteryID: original.LotteryID, WebRID: "2002", EndTime: original.EndTime},
			{LotteryID: "1002", WebRID: "2003", EndTime: 180},
		},
		RedBags: []collectedBrowserRedBag{{RedBagID: original.LotteryID, WebRID: "2002", EndTime: 160}},
	})
	retry := queue.snapshot(minimumEnd)
	if retry.count() != 3 || retry.Lotteries[0].WebRID != original.WebRID || retry.RedBags[0].WebRID != "2002" {
		t.Fatalf("wrong pending records: %+v", retry)
	}

	queue.removePrefix(inFlight)
	next := queue.snapshot(minimumEnd)
	if len(next.Lotteries) != 1 || len(next.RedBags) != 1 ||
		next.Lotteries[0].LotteryID != "1002" || next.RedBags[0].RedBagID != original.LotteryID {
		t.Fatalf("acknowledgement removed records outside its request: %+v", next)
	}
}

func TestCollectionUploadSplitsRequestsAtLocalLimit(t *testing.T) {
	queue := &collectionUploadQueue{ready: make(chan struct{}, 1)}
	conditions := strings.Repeat("x", 600_000)
	queue.add(browserActivities{Lotteries: []collectedBrowserLottery{
		{LotteryID: "1001", Conditions: conditions, EndTime: 180},
		{LotteryID: "1002", Conditions: conditions, EndTime: 180},
		{LotteryID: "1003", EndTime: 90},
	}})

	for _, id := range []string{"1001", "1002"} {
		batch, payload, err := collectionUploadPayload(queue.snapshot(100))
		if err != nil || len(payload) > 1<<20 || batch.count() != 1 || batch.Lotteries[0].LotteryID != id {
			t.Fatalf("invalid request for %s: %d items, %d bytes, %v", id, batch.count(), len(payload), err)
		}
		queue.removePrefix(batch)
	}
	if pending := queue.snapshot(100); pending.count() != 0 {
		t.Fatalf("%d activities left after accepting both valid batches", pending.count())
	}
}

func TestCollectionUploadContinuesAfterOversizedActivity(t *testing.T) {
	queue := &collectionUploadQueue{ready: make(chan struct{}, 1)}
	expires := time.Now().Add(2 * time.Minute).Unix()
	queue.add(browserActivities{
		Lotteries: []collectedBrowserLottery{
			{LotteryID: "1001", WebRID: "2001", Conditions: strings.Repeat("x", 1<<20), EndTime: expires},
			{LotteryID: "1002", WebRID: "2002", EndTime: expires},
		},
		RedBags: []collectedBrowserRedBag{{RedBagID: "1001", WebRID: "2003", EndTime: expires}},
	})

	workspace := newWorkspace()
	workspace.token = "collection-upload-fixture"
	var uploaded []string
	requests := 0
	workspace.client.Transport = matchResultTransport(func(request *http.Request) (*http.Response, error) {
		requests++
		payload, err := io.ReadAll(request.Body)
		if err != nil {
			return nil, err
		}
		if len(payload) > 1<<20 {
			return &http.Response{StatusCode: 400, Body: io.NopCloser(strings.NewReader(`{"code":400,"message":"payload too large"}`))}, nil
		}
		var batch browserActivities
		if err := json.Unmarshal(payload, &batch); err != nil {
			return nil, err
		}
		for _, lottery := range batch.Lotteries {
			uploaded = append(uploaded, "lottery:"+lottery.LotteryID)
		}
		for _, redBag := range batch.RedBags {
			uploaded = append(uploaded, "redBag:"+redBag.RedBagID)
		}
		return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(`{"code":200}`))}, nil
	})
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	var submitted int
	err := workspace.uploadCollectedActivities(ctx, workspace.token, queue, func(_, lotteries, redBags int) {
		submitted += lotteries + redBags
		if submitted == 2 {
			cancel()
		}
	})
	slices.Sort(uploaded)
	if err != nil || !slices.Equal(uploaded, []string{"lottery:1002", "redBag:1001"}) || submitted != 2 || requests != 2 || queue.snapshot(0).count() != 0 {
		t.Fatalf("upload = %v; submitted = %d, requests = %d, err = %v", uploaded, submitted, requests, err)
	}
}
