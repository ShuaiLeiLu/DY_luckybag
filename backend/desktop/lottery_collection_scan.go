package main

import (
	"context"
	"errors"
	"math/rand/v2"
	"net/http"
	"sync"
	"sync/atomic"
	"time"

	"github.com/mxschmitt/playwright-go"
)

type collectionWorker struct {
	page           playwright.Page
	details        playwright.APIRequestContext
	unavailable    atomic.Bool
	onExit         func(playwright.Page)
	lotteryDetails func() playwright.APIRequestContext
}

func (workspace *Workspace) scanLotterySources(ctx context.Context, token string, sources []*collectionSource, threads int, closePages func(), reconnected <-chan struct{}, progress func(int, int, int)) (scanErr error) {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	stopClosing := context.AfterFunc(ctx, closePages)
	defer stopClosing()
	if len(sources) == 0 || threads <= 0 {
		return nil
	}
	var activeSources atomic.Int32
	activeSources.Store(int32(len(sources)))
	for _, source := range sources {
		stop := func(playwright.Page) {
			if source.unavailable.CompareAndSwap(false, true) && activeSources.Add(-1) == 0 {
				cancel()
			}
		}
		source.listing.OnClose(stop)
		source.listing.OnCrash(stop)
		defer source.listing.RemoveListener("close", stop)
		defer source.listing.RemoveListener("crash", stop)
		if source.listing.IsClosed() {
			stop(source.listing)
		}
	}
	var progressMu sync.Mutex
	report := func(checked, lotteries, redBags int) {
		progressMu.Lock()
		defer progressMu.Unlock()
		progress(checked, lotteries, redBags)
	}
	upload := &collectionUploadQueue{ready: make(chan struct{}, 1)}
	uploadFinished := make(chan error, 1)
	go func() {
		err := workspace.uploadCollectedActivities(ctx, token, upload, report)
		uploadFinished <- err
		if err != nil {
			cancel()
		}
	}()
	defer func() {
		cancel()
		if err := <-uploadFinished; err != nil {
			scanErr = err
		}
	}()
	submit := func(activities browserActivities) bool {
		if ctx.Err() != nil {
			return false
		}
		upload.add(activities)
		return true
	}

	check := workspace.browserSessionCheck(ctx, token)
	for {
		if err := check(); err != nil {
			return err
		}
		source := pickCollectionSource(sources)
		if source == nil {
			if !waitLotteryTick(ctx, 5*time.Second) {
				return ctx.Err()
			}
			continue
		}
		listing := source.listing
		workspace.mu.Lock()
		scope := workspace.lotteryCollectionScopeLocked()
		workspace.mu.Unlock()
		roomIDs, err := discoverCollectionRooms(ctx, listing, func() collectionRoomIDs {
			return readCollectionFeed(listing.Context().Request(), collectionFeedURL)
		})
		if ctx.Err() != nil {
			return ctx.Err()
		}
		if errors.Is(err, errCollectionRateLimited) {
			return err
		}
		if source.unavailable.Load() || listing.IsClosed() || errors.Is(err, errCollectionDiscoveryRetry) {
			if !waitLotteryTick(ctx, 2*time.Second+rand.N(3*time.Second)) {
				return ctx.Err()
			}
			continue
		}
		if err != nil {
			return err
		}
		switch scope {
		case "lottery":
			roomIDs.RedBag = nil
		case "redBag":
			roomIDs.Lottery = nil
		}
		delay := collectionRoundInterval
		if len(roomIDs.Lottery)+len(roomIDs.RedBag) > 0 {
			pending, err := workspace.uncollectedActivityRooms(ctx, token, roomIDs)
			switch {
			case errors.Is(err, errCollectionCheckRetry):
				delay = collectionCheckRetryInterval
			case err != nil:
				return err
			default:
				if collectErr := workspace.collectSourceRoomBatch(ctx, token, source, sources, threads, pending, submit, report); collectErr != nil {
					return collectErr
				}
			}
		}
		timer := time.NewTimer(delay)
		var sessionReady <-chan struct{}
		if delay == collectionRoundInterval {
			sessionReady = reconnected
		}
		select {
		case <-ctx.Done():
			timer.Stop()
			return ctx.Err()
		case <-sessionReady:
			timer.Stop()
		case <-timer.C:
		}
	}
}

func bindCollectionWorkers(pages []playwright.Page) ([]collectionWorker, func()) {
	workers := make([]collectionWorker, len(pages))
	for index, page := range pages {
		worker := &workers[index]
		worker.page, worker.details = page, page.Context().Request()
		worker.onExit = func(playwright.Page) {
			worker.unavailable.Store(true)
		}
		page.OnClose(worker.onExit)
		page.OnCrash(worker.onExit)
		if page.IsClosed() {
			worker.onExit(page)
		}
	}
	return workers, func() {
		for index := range workers {
			worker := &workers[index]
			worker.page.RemoveListener("close", worker.onExit)
			worker.page.RemoveListener("crash", worker.onExit)
		}
	}
}

func (workspace *Workspace) collectSourceRoomBatch(ctx context.Context, token string, source *collectionSource, sources []*collectionSource, threads int, pending collectionRoomIDs, submit func(browserActivities) bool, progress func(int, int, int)) error {
	work := pending.workItems()
	workerCount := min(threads, len(work))
	if workerCount <= 0 {
		return ctx.Err()
	}
	if source == nil || source.listing.IsClosed() {
		return ctx.Err()
	}
	available := make([]*collectionSource, 0, len(sources))
	for _, candidate := range sources {
		if !candidate.unavailable.Load() && !candidate.listing.IsClosed() {
			available = append(available, candidate)
		}
	}
	if len(available) == 0 {
		return ctx.Err()
	}
	type workerPage struct {
		page    playwright.Page
		details playwright.APIRequestContext
	}
	created := make([]workerPage, 0, workerCount)
	for index := 0; index < workerCount; index++ {
		if ctx.Err() != nil {
			break
		}
		candidate := available[index%len(available)]
		if candidate.listing.IsClosed() {
			continue
		}
		page, err := candidate.listing.Context().NewPage()
		if err != nil {
			continue
		}
		created = append(created, workerPage{page: page, details: candidate.listing.Context().Request()})
	}
	if len(created) == 0 {
		return ctx.Err()
	}
	pages := make([]playwright.Page, 0, len(created))
	for _, worker := range created {
		pages = append(pages, worker.page)
	}
	closePages := sync.OnceFunc(func() {
		for _, page := range pages {
			if !page.IsClosed() {
				_ = page.Close()
			}
		}
	})
	defer closePages()
	stopClosing := context.AfterFunc(ctx, closePages)
	defer stopClosing()
	workers, unbindWorkers := bindCollectionWorkers(pages)
	defer unbindWorkers()
	for index := range workers {
		details := created[index].details
		workers[index].lotteryDetails = func() playwright.APIRequestContext {
			return details
		}
	}
	return workspace.collectRoomBatch(ctx, token, workers, work, submit, progress)
}

func (workspace *Workspace) collectRoomBatch(ctx context.Context, token string, workers []collectionWorker, work []collectionRoomWork, submit func(browserActivities) bool, progress func(int, int, int)) error {
	queue := make(chan collectionRoomWork, len(work))
	for _, item := range work {
		queue <- item
	}
	close(queue)

	round, cancel := context.WithCancel(ctx)
	defer cancel()
	detailRequests, stopDetailRequests := context.WithCancel(round)
	defer stopDetailRequests()
	check := workspace.browserSessionCheck(round, token)
	var results sync.Mutex
	var firstError error
	var running sync.WaitGroup
	for index := range workers {
		worker := &workers[index]
		if worker.unavailable.Load() {
			continue
		}
		running.Go(func() {
			for !worker.unavailable.Load() && round.Err() == nil {
				item, queued := <-queue
				if !queued {
					return
				}
				err := check()
				collected := 0
				if err == nil {
					room, remaining, feedEntry := item.webRID, item.kinds, item.feedEntry
					if feedEntry != nil && worker.details != nil && detailRequests.Err() == nil {
						activities, rejected, denial := readCollectionRoomDetails(detailRequests, worker.details, room, *feedEntry, remaining, worker.lotteryDetails)
						remaining &^= rejected
						if denial == http.StatusTooManyRequests {
							stopDetailRequests()
						}
						if activities.count() != 0 && !worker.unavailable.Load() && round.Err() == nil && submit(activities) {
							collected = activities.count()
							if len(activities.Lotteries) != 0 {
								remaining &^= collectLottery
							}
							if len(activities.RedBags) != 0 {
								remaining &^= collectRedBag
							}
						}
						if denial != 0 {
							remaining = 0
						}
					}
					if remaining != 0 && !worker.unavailable.Load() && detailRequests.Err() == nil {
						var pageCollected int
						pageCollected, err = collectBrowserRoom(round, worker.page, liveHome+room, remaining, feedEntry, submit)
						collected += pageCollected
					}
					if errors.Is(err, playwright.ErrTargetClosed) {
						worker.onExit(worker.page)
						err = nil
					}
				}
				results.Lock()
				if round.Err() == nil {
					if err != nil {
						firstError = err
						cancel()
					} else if !worker.unavailable.Load() || collected > 0 {
						progress(1, 0, 0)
					}
				}
				results.Unlock()
			}
		})
	}
	running.Wait()
	if firstError != nil {
		return firstError
	}
	if detailRequests.Err() != nil && round.Err() == nil {
		return errCollectionRateLimited
	}
	return ctx.Err()
}

func collectBrowserRoom(ctx context.Context, page playwright.Page, destination string, wanted collectionKinds, feedEntry *browserRoomEntry, submit func(browserActivities) bool) (int, error) {
	if err := ctx.Err(); err != nil {
		return 0, err
	}
	navigationTimeout := collectionRoomNavigationLimit
	if deadline, ok := ctx.Deadline(); ok {
		navigationTimeout = min(navigationTimeout, time.Until(deadline))
	}
	observed := observeBrowserCollection(page, destination)
	defer observed.stop()
	if err := loadPlaywrightPage(page, destination, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateCommit,
		Timeout:   playwright.Float(max(1, float64(navigationTimeout.Milliseconds()))),
	}); err != nil {
		if page.IsClosed() || errors.Is(err, playwright.ErrTargetClosed) {
			return 0, playwright.ErrTargetClosed
		}
		if errors.Is(err, errPlaywrightPage) {
			// A closing target can abort navigation before Playwright emits the close event.
			timer := time.NewTimer(250 * time.Millisecond)
			defer timer.Stop()
			select {
			case <-observed.closed:
				return 0, playwright.ErrTargetClosed
			case <-ctx.Done():
				return 0, ctx.Err()
			case <-timer.C:
			}
		}
		return 0, nil
	}
	roomCtx, cancel := context.WithTimeout(ctx, collectionRoomLimit)
	defer cancel()
	collected := 0
	waitForBrowserActivities(roomCtx, page, destination, wanted, observed, collectionPanelWindow, feedEntry, func(activities browserActivities) bool {
		if ctx.Err() != nil || !submit(activities) {
			return false
		}
		collected += activities.count()
		return true
	})
	return collected, nil
}
