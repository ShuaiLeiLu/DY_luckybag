package main

import (
	"strings"
	"testing"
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

	queue.acknowledge(inFlight)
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
		queue.acknowledge(batch)
	}
	if pending := queue.snapshot(100); pending.count() != 0 {
		t.Fatalf("%d activities left after accepting both valid batches", pending.count())
	}
}
