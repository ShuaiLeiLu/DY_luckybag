package main

import "testing"

func TestAutomaticCollectionUsesTaskAndRestTemplateTypes(t *testing.T) {
	for _, test := range []struct {
		name, main, rest, scope string
	}{
		{"lottery only", "lottery", "", "lottery"},
		{"red bag only", "redBag", "", "redBag"},
		{"temporary red bag", "lottery", "redBag", "all"},
		{"temporary lottery", "redBag", "lottery", "all"},
		{"same temporary type", "redBag", "redBag", "redBag"},
		{"older task reply", "", "", "all"},
	} {
		t.Run(test.name, func(t *testing.T) {
			workspace := newWorkspace()
			workspace.collectionScope = "lottery"
			workspace.collection = &lotteryCollectionJob{state: lotteryCollectionState{Status: "running", Automatic: true}}
			workspace.liveLottery = map[int64]*workspaceLiveLottery{
				1: {collectionKinds: taskCollectionKinds(test.main, test.rest)},
			}
			if scope := workspace.lotteryCollectionStateLocked().Scope; scope != test.scope {
				t.Fatalf("collected %s with main %q and temporary %q, want %s", scope, test.main, test.rest, test.scope)
			}
			workspace.collection.state.Status = "stopped"
			if scope := workspace.lotteryCollectionStateLocked().Scope; scope != "lottery" {
				t.Fatalf("manual scope changed to %q", scope)
			}
		})
	}
}

func TestAutomaticCollectionIncludesAllActiveWindows(t *testing.T) {
	workspace := newWorkspace()
	workspace.collection = &lotteryCollectionJob{state: lotteryCollectionState{Status: "running", Automatic: true}}
	workspace.liveLottery = map[int64]*workspaceLiveLottery{
		1: {collectionKinds: taskCollectionKinds("lottery", "")},
		2: {collectionKinds: taskCollectionKinds("redBag", "")},
	}
	if scope := workspace.lotteryCollectionScopeLocked(); scope != "all" {
		t.Fatalf("mixed windows collected %q", scope)
	}
	delete(workspace.liveLottery, 1)
	if scope := workspace.lotteryCollectionScopeLocked(); scope != "redBag" {
		t.Fatalf("remaining red bag task collected %q", scope)
	}
}
