package main

import "slices"

type collectionRoomIDs struct {
	Lottery     []string `json:"lotteryWebRidList"`
	RedBag      []string `json:"redBagWebRidList"`
	entries     map[string]browserRoomEntry
	conflicts   map[string]struct{}
	rateLimited bool
}

type collectionRoomWork struct {
	webRID    string
	kinds     collectionKinds
	feedEntry *browserRoomEntry
}

func (rooms collectionRoomIDs) workItems() []collectionRoomWork {
	work := make([]collectionRoomWork, 0, len(rooms.Lottery)+len(rooms.RedBag))
	indexes := make(map[string]int)
	for _, group := range []struct {
		rooms []string
		kind  collectionKinds
	}{{rooms.Lottery, collectLottery}, {rooms.RedBag, collectRedBag}} {
		for _, webRID := range group.rooms {
			if index, exists := indexes[webRID]; exists {
				work[index].kinds |= group.kind
				continue
			}
			item := collectionRoomWork{webRID: webRID, kinds: group.kind}
			if entry, exists := rooms.entries[webRID]; exists {
				item.feedEntry = &entry
			}
			indexes[webRID] = len(work)
			work = append(work, item)
		}
	}
	return work
}

func (rooms *collectionRoomIDs) rejectIdentity(id string) {
	if rooms.conflicts == nil {
		rooms.conflicts = make(map[string]struct{})
	}
	rooms.conflicts[id] = struct{}{}
	delete(rooms.entries, id)
}

func (rooms *collectionRoomIDs) addEntry(id string, entry browserRoomEntry) {
	if _, rejected := rooms.conflicts[id]; rejected {
		return
	}
	if previous, exists := rooms.entries[id]; exists {
		if previous.RoomID != entry.RoomID {
			rooms.rejectIdentity(id)
		}
		return
	}
	if rooms.entries == nil {
		rooms.entries = make(map[string]browserRoomEntry)
	}
	rooms.entries[id] = entry
}

func (rooms *collectionRoomIDs) mergeFeed(next collectionRoomIDs) {
	for _, id := range next.Lottery {
		if !slices.Contains(rooms.Lottery, id) {
			rooms.Lottery = append(rooms.Lottery, id)
		}
	}
	for _, id := range next.RedBag {
		if !slices.Contains(rooms.RedBag, id) {
			rooms.RedBag = append(rooms.RedBag, id)
		}
	}
	for id := range next.conflicts {
		rooms.rejectIdentity(id)
	}
	for id, entry := range next.entries {
		rooms.addEntry(id, entry)
	}
}
