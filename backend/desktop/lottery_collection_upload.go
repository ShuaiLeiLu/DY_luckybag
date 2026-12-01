package main

import (
	"context"
	"encoding/json"
	"errors"
	"log"
	"slices"
	"sync"
	"time"
)

var errCollectionActivityTooLarge = errors.New("单条采集活动超过本机接口请求上限")

type collectionUploadQueue struct {
	mu      sync.Mutex
	pending browserActivities
	ready   chan struct{}
}

func (queue *collectionUploadQueue) add(activities browserActivities) {
	queue.mu.Lock()
	for _, lottery := range activities.Lotteries {
		if !slices.ContainsFunc(queue.pending.Lotteries, func(queued collectedBrowserLottery) bool {
			return queued.LotteryID == lottery.LotteryID
		}) {
			queue.pending.Lotteries = append(queue.pending.Lotteries, lottery)
		}
	}
	for _, bag := range activities.RedBags {
		if !slices.ContainsFunc(queue.pending.RedBags, func(queued collectedBrowserRedBag) bool {
			return queued.RedBagID == bag.RedBagID
		}) {
			queue.pending.RedBags = append(queue.pending.RedBags, bag)
		}
	}
	queue.mu.Unlock()
	select {
	case queue.ready <- struct{}{}:
	default:
	}
}

func (queue *collectionUploadQueue) snapshot(minimumEnd int64) browserActivities {
	queue.mu.Lock()
	defer queue.mu.Unlock()
	queue.pending.Lotteries = slices.DeleteFunc(queue.pending.Lotteries, func(item collectedBrowserLottery) bool {
		return item.EndTime < minimumEnd
	})
	queue.pending.RedBags = slices.DeleteFunc(queue.pending.RedBags, func(item collectedBrowserRedBag) bool {
		return item.EndTime < minimumEnd
	})
	return browserActivities{
		Lotteries: slices.Clone(queue.pending.Lotteries),
		RedBags:   slices.Clone(queue.pending.RedBags),
	}
}

func (queue *collectionUploadQueue) removePrefix(batch browserActivities) {
	queue.mu.Lock()
	defer queue.mu.Unlock()
	// The uploader holds the snapshot's prefixes while concurrent producers append new entries.
	queue.pending.Lotteries = slices.Delete(queue.pending.Lotteries, 0, len(batch.Lotteries))
	queue.pending.RedBags = slices.Delete(queue.pending.RedBags, 0, len(batch.RedBags))
}

func collectionUploadPayload(batch browserActivities) (browserActivities, []byte, error) {
	const maxRequestBytes = 1 << 20 // The local Go API's JSON body limit.
	for {
		payload, err := json.Marshal(batch)
		if err != nil || len(payload) <= maxRequestBytes {
			return batch, payload, err
		}
		if batch.count() == 1 {
			return batch, nil, errCollectionActivityTooLarge
		}
		if len(batch.Lotteries) >= len(batch.RedBags) {
			batch.Lotteries = batch.Lotteries[:len(batch.Lotteries)/2]
		} else {
			batch.RedBags = batch.RedBags[:len(batch.RedBags)/2]
		}
	}
}

func collectionRoomCount(kind string, batch browserActivities) int {
	rooms := make(map[string]struct{})
	if kind == "lottery" {
		for _, item := range batch.Lotteries {
			key := item.WebRID
			if key == "" {
				key = item.RoomID
			}
			if key != "" {
				rooms[key] = struct{}{}
			}
		}
		return len(rooms)
	}
	for _, item := range batch.RedBags {
		key := item.WebRID
		if key == "" {
			key = item.RoomID
		}
		if key != "" {
			rooms[key] = struct{}{}
		}
	}
	return len(rooms)
}

func (workspace *Workspace) uploadCollectedActivities(ctx context.Context, token string, queue *collectionUploadQueue, progress func(int, int, int)) error {
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-queue.ready:
		}
		for ctx.Err() == nil {
			// The local intake requires at least one minute of remaining activity time.
			pending := queue.snapshot(time.Now().Unix() + 60)
			if pending.count() == 0 {
				break
			}
			batch, payload, err := collectionUploadPayload(pending)
			if errors.Is(err, errCollectionActivityTooLarge) {
				queue.removePrefix(batch)
				log.Printf("collection upload skipped one activity: %s", err)
				continue
			}
			if err != nil {
				return errors.New("无法保存采集的直播活动")
			}
			result := workspace.saveBrowserActivityPayload(ctx, token, payload)
			if result.Code == 200 {
				queue.removePrefix(batch)
				progress(0, collectionRoomCount("lottery", batch), collectionRoomCount("redBag", batch))
				continue
			}
			if ctx.Err() != nil {
				return nil
			}
			if !result.Retryable {
				return errors.New(result.Message)
			}
			if !waitLotteryTick(ctx, collectionUploadRetryInterval) {
				return nil
			}
		}
	}
}
