package main

import (
	"context"
	"encoding/json"
	"net/http"
	"net/url"
	"slices"
	"testing"

	"github.com/mxschmitt/playwright-go"
)

func TestCollectionGroupSourcesUseOnlyOwnedSelectedGroups(t *testing.T) {
	groups := json.RawMessage(`[{"id":1,"windows":[{"id":10},{"id":11}]},{"id":2,"windows":[{"id":20},{"id":21}]},{"id":3,"windows":[{"id":30}]}]`)
	for _, test := range []struct {
		name     string
		selected []int64
		want     []int64
	}{
		{"one selected window uses its group", []int64{10}, []int64{10, 11}},
		{"one group once", []int64{10, 11}, []int64{10, 11}},
		{"selected groups include their other windows", []int64{10, 21}, []int64{10, 11, 20, 21}},
		{"unowned or deleted selection", []int64{10, 99}, nil},
		{"duplicate task window", []int64{10, 10}, nil},
		{"no selected windows", nil, nil},
	} {
		t.Run(test.name, func(t *testing.T) {
			windows, ok := groupCollectionWindowIDs(groups, test.selected)
			if ok != (test.want != nil) || !slices.Equal(windows, test.want) {
				t.Fatalf("got %v, %t, want %v", windows, ok, test.want)
			}
		})
	}
}

func TestCollectionRoomUsesLotterySourceAndRetainsRedBagSource(t *testing.T) {
	var lotteryPaths, listingPaths []string
	makeClient := func(paths *[]string, result int) playwright.APIRequestContext {
		return collectionDetailTestClient{get: func(endpoint string, _ ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
			address, err := url.Parse(endpoint)
			if err != nil || address.Query().Get("room_id") != "9001" {
				t.Fatalf("unexpected room detail URL %q", endpoint)
			}
			*paths = append(*paths, address.Path)
			return collectionDetailTestResponse{status: result, body: `{"status_code":0,"data":[]}`}, nil
		}}
	}
	listing := makeClient(&listingPaths, http.StatusOK)
	lottery := makeClient(&lotteryPaths, http.StatusOK)
	_, rejected, denied := readCollectionRoomDetails(context.Background(), listing, "9000", browserRoomEntry{RoomID: "9001"},
		collectLottery|collectRedBag, func() playwright.APIRequestContext { return lottery })
	if rejected != 0 || denied != 0 || !slices.Equal(lotteryPaths, []string{lotteryDetailsPath}) || !slices.Equal(listingPaths, []string{redBagDetailsPath}) {
		t.Fatalf("unexpected detail sources: %v, %v, status %d", lotteryPaths, listingPaths, denied)
	}
	listingPaths, lotteryPaths = nil, nil
	lottery = makeClient(&lotteryPaths, http.StatusTooManyRequests)
	_, rejected, denied = readCollectionRoomDetails(context.Background(), listing, "9000", browserRoomEntry{RoomID: "9001"},
		collectLottery|collectRedBag, func() playwright.APIRequestContext { return lottery })
	if rejected != 0 || denied != http.StatusTooManyRequests || len(listingPaths) != 0 || !slices.Equal(lotteryPaths, []string{lotteryDetailsPath}) {
		t.Fatalf("detail requests continued after a rate limit: %v, %v", lotteryPaths, listingPaths)
	}
	limited := collectionDetailTestClient{get: func(string, ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
		return collectionDetailTestResponse{status: http.StatusTooManyRequests}, nil
	}}
	if reply := readCollectionFeed(limited, collectionFeedURL); !reply.rateLimited {
		t.Fatal("feed could not distinguish a rate limit from an empty activity list")
	}
}

type collectionTestListing struct {
	playwright.Page
	closed bool
}

func (listing collectionTestListing) IsClosed() bool { return listing.closed }

func TestCollectionGroupPickerSkipsUnavailableSessions(t *testing.T) {
	online := &collectionSource{listing: collectionTestListing{}, session: &liveAccountSession{status: "online"}}
	offline := &collectionSource{listing: collectionTestListing{}, session: &liveAccountSession{status: "offline"}}
	closed := &collectionSource{listing: collectionTestListing{closed: true}, session: &liveAccountSession{status: "online"}}
	crashed := &collectionSource{listing: collectionTestListing{}, session: &liveAccountSession{status: "online"}}
	crashed.unavailable.Store(true)
	if source := pickCollectionSource([]*collectionSource{closed, offline, online, crashed}); source != online {
		t.Fatal("picker did not return the only usable source")
	}
	if source := pickCollectionSource([]*collectionSource{closed, offline, crashed}); source != nil {
		t.Fatal("picker selected an unavailable source")
	}
}

func TestScheduledCollectionRetainsCurrentSourceAndQueuesReplacement(t *testing.T) {
	workspace := newWorkspace()
	workspace.token, workspace.userID = "scheduled-fixture", 12
	current := &lotteryCollectionJob{state: lotteryCollectionState{Status: "running"}}
	workspace.collection = current
	planSources := []string{"verified-plan-profile", "shared-profile"}
	workspace.startScheduledCollectionLocked(planSources)
	if workspace.collection != current || current.restartForTasks {
		t.Fatal("a scheduled plan replaced the existing collector")
	}
	current.state.Status = "stopping"
	workspace.startScheduledCollectionLocked(planSources)
	if workspace.collection != current || !current.restartForTasks || !slices.Equal(current.restartDirectories, planSources) {
		t.Fatal("the old collector did not retain the new plan's sources for its replacement")
	}
	workspace.startScheduledCollectionLocked([]string{"another-plan-profile", "shared-profile"})
	if want := []string{"verified-plan-profile", "shared-profile", "another-plan-profile"}; !slices.Equal(current.restartDirectories, want) {
		t.Fatalf("pending collection sources = %v, want %v", current.restartDirectories, want)
	}
	workspace.stopTaskLotteryCollectionLocked()
	if current.restartForTasks || len(current.restartDirectories) != 0 {
		t.Fatal("stopping tasks kept an obsolete plan's pending collector source")
	}
}

func TestScheduledCollectionReusesPreparedCookiePool(t *testing.T) {
	workspace := newWorkspace()
	workspace.token, workspace.userID = "scheduled-fixture", 12
	workspace.onlineCount = nil
	workspace.browsers.stopped = true
	workspace.scheduledCollectionCookies = normalizeCollectionCookies([]string{"sessionid=fixture", "sessionid=fixture"})

	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	defer workspace.clearLotteryCollectionLocked()
	workspace.collection = &lotteryCollectionJob{state: lotteryCollectionState{Status: "stopped"}, cancel: func() {}}
	workspace.startScheduledCollectionLocked([]string{"plan-profile"})
	if job := workspace.collection; job == nil || !job.state.Automatic || job.state.AvailableCK != 1 || job.state.TotalCK != 1 {
		t.Fatal("the scheduled plan bypassed the prepared CK pool")
	}

	workspace.clearLiveScheduleDispatchLocked()
	if len(workspace.scheduledCollectionCookies) != 0 {
		t.Fatal("ending a session retained the scheduled CK pool")
	}
	workspace.clearLotteryCollectionLocked()
	workspace.startScheduledCollectionLocked([]string{"plan-profile"})
	if job := workspace.collection; job == nil || !job.state.Automatic || job.state.AvailableCK != 0 {
		t.Fatal("a plan without available CKs did not prepare its group profiles")
	}
}

func TestScheduledCollectionReplacesUnavailableGroupSources(t *testing.T) {
	online := &collectionSource{listing: collectionTestListing{}, session: &liveAccountSession{status: "online"}}
	offline := &collectionSource{listing: collectionTestListing{}, session: &liveAccountSession{status: "offline"}}
	closed := &collectionSource{listing: collectionTestListing{closed: true}, session: &liveAccountSession{status: "online"}}
	crashed := &collectionSource{listing: collectionTestListing{}, session: &liveAccountSession{status: "online"}}
	crashed.unavailable.Store(true)
	for _, test := range []struct {
		name    string
		sources []*collectionSource
		replace bool
	}{
		{"one source still online", []*collectionSource{offline, online}, false},
		{"sources offline or closed", []*collectionSource{offline, closed, crashed}, true},
		{"initial preparation not finished", nil, false},
	} {
		t.Run(test.name, func(t *testing.T) {
			workspace := newWorkspace()
			workspace.token, workspace.userID = "scheduled-fixture", 12
			ctx, cancel := context.WithCancel(context.Background())
			defer cancel()
			current := &lotteryCollectionJob{
				state:        lotteryCollectionState{Status: "running", Automatic: true},
				groupSources: test.sources,
				cancel:       cancel,
			}
			workspace.collection = current
			planSources := []string{"new-plan-profile"}
			workspace.startScheduledCollectionLocked(planSources)
			if test.replace {
				if workspace.collection != current || ctx.Err() == nil || current.state.Status != "stopping" ||
					!current.restartForTasks || !slices.Equal(current.restartDirectories, planSources) {
					t.Fatal("an unavailable collection must stop and prepare the new plan's sources after cleanup")
				}
			} else if workspace.collection != current || ctx.Err() != nil || current.state.Status != "running" || current.restartForTasks {
				t.Fatal("a collector with a usable or still preparing source must remain active")
			}
		})
	}
}
