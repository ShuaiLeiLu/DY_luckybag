package main

import (
	"encoding/json"
	"errors"
	"math"
	"strconv"
	"strings"
	"time"
	"unicode"

	"github.com/mxschmitt/playwright-go"
)

const redBagDetailsPath = "/webcast/luckybox/box/list/"

type collectedBrowserRedBag struct {
	WebRID         string   `json:"webRid"`
	RoomID         string   `json:"roomId"`
	RedBagID       string   `json:"redBagId"`
	EndTime        int64    `json:"endTime"`
	Type           int      `json:"type"`
	SubType        string   `json:"redBagSubType"`
	OnlineTotal    *int64   `json:"onlineTotal,omitempty"`
	PrizeCount     int64    `json:"prizeCount"`
	CopiesCount    *int64   `json:"copiesCount,omitempty"`
	AverageDiamond *float64 `json:"averageDiamond,omitempty"`
}

type browserRedBagIdentity struct {
	ID           browserNumericID `json:"box_id_str"`
	SendMillis   json.Number      `json:"send_time"`
	DelaySeconds int64            `json:"delay_time"`
}

type browserRedBag struct {
	browserRedBagIdentity
	DiamondCount *json.Number `json:"diamond_count"`
	Title        string       `json:"title"`
	Extra        string       `json:"biz_extra"`
	BusinessType any          `json:"business_type"`
}

func browserRedBagRows(request playwright.Request) []json.RawMessage {
	var reply struct {
		Status *int              `json:"status_code"`
		Data   []json.RawMessage `json:"data"`
	}
	if !readBrowserResponse(request, &reply) || reply.Status == nil || *reply.Status != 0 {
		return nil
	}
	return reply.Data
}

func readBrowserRedBags(request playwright.Request, webRID, roomID string, onlineTotal *int64) []collectedBrowserRedBag {
	return collectBrowserRedBagRows(browserRedBagRows(request), webRID, roomID, time.Now().Unix()+60, onlineTotal)
}

func collectBrowserRedBagRows(rows []json.RawMessage, webRID, roomID string, minimumEnd int64, onlineTotal *int64) []collectedBrowserRedBag {
	seen := make(map[string]bool)
	var records []collectedBrowserRedBag
	for _, row := range rows {
		var bag browserRedBag
		decodeErr := json.Unmarshal(row, &bag)
		record, err := bag.collectionRecord(webRID, roomID, minimumEnd)
		if err != nil {
			// The original worker assembles the whole reply before submitting any activity.
			return nil
		}
		if decodeErr != nil || record == nil || seen[record.RedBagID] {
			continue
		}
		// The original uploader keeps the first packet with this ID in the batch.
		seen[record.RedBagID] = true
		record.OnlineTotal = onlineTotal
		records = append(records, *record)
	}
	return records
}

func (bag browserRedBagIdentity) drawTime() int64 {
	sent, err := bag.SendMillis.Int64()
	start := sent / 1000
	if err != nil || start <= 0 || bag.DelaySeconds > math.MaxInt64-start {
		return 0
	}
	return max(0, start+bag.DelaySeconds)
}

func (bag browserRedBag) prizeCount() (int64, error) {
	if bag.DiamondCount == nil {
		return 0, nil
	}
	return bag.DiamondCount.Int64()
}

func (bag browserRedBag) collectionRecord(webRID, roomID string, minimumEnd int64) (*collectedBrowserRedBag, error) {
	kind, subtype, rawTags, err := bag.classification()
	if err != nil || subtype == "" {
		return nil, err
	}
	if len(rawTags) == 0 || string(rawTags) == "null" {
		return nil, errors.New("红包详情缺少整组标签")
	}
	end := bag.drawTime()
	prizeCount, err := bag.prizeCount()
	id := string(bag.ID)
	if !liveRoomID.MatchString(id) || end < minimumEnd || err != nil || prizeCount < 0 {
		return nil, nil
	}
	record := &collectedBrowserRedBag{
		WebRID: webRID, RoomID: roomID, RedBagID: id, EndTime: end,
		Type: kind, SubType: subtype, PrizeCount: prizeCount,
	}
	tagIndex := browserRedBagCopiesTagIndex(bag.BusinessType)
	var tags []json.RawMessage
	if tagIndex >= 0 && json.Unmarshal(rawTags, &tags) == nil && len(tags) > tagIndex {
		if copies, known := browserRedBagCopies(tags[tagIndex]); known {
			record.CopiesCount = &copies
			if copies > 0 {
				average := math.Round(float64(record.PrizeCount) / float64(copies))
				record.AverageDiamond = &average
			}
		}
	}
	return record, nil
}

func (bag browserRedBag) classification() (kind int, subtype string, tags json.RawMessage, err error) {
	var extra *struct {
		Tab  json.RawMessage `json:"box_tab_type"`
		Tags json.RawMessage `json:"tags"`
	}
	if err := json.Unmarshal([]byte(bag.Extra), &extra); err != nil {
		return 0, "", nil, err
	}
	if extra == nil {
		return 0, "", nil, errors.New("红包详情缺少业务数据")
	}
	tab := browserRedBagTabType(extra.Tab)
	switch bag.Title {
	case "钻石红包":
		kind = 1
		switch tab {
		case -1:
			subtype = "common_diamond"
		case 7:
			subtype = "like_diamond"
		case 9:
			subtype = "heart_diamond"
		}
	case "礼物红包":
		kind = 2
		switch tab {
		case -1:
			subtype = "common_gift"
		case 1:
			subtype = "popular_gift"
		case 2:
			subtype = "fansclub_gift"
		}
	}
	return kind, subtype, extra.Tags, nil
}

func browserRedBagTabType(raw json.RawMessage) int {
	if len(raw) == 0 {
		return -1
	}
	var value any
	if json.Unmarshal(raw, &value) != nil {
		return 0
	}
	switch value {
	case nil, "":
		return -1
	case true:
		return 1
	}
	var number float64
	switch value := unwrapBrowserSingleArray(value).(type) {
	case float64:
		number = value
	case string:
		number = browserStringNumber(value)
	}
	switch number {
	case 1, 2, 7, 9:
		return int(number)
	default:
		return 0
	}
}

func browserStringNumber(value string) float64 {
	value = strings.TrimFunc(value, func(r rune) bool { return unicode.IsSpace(r) || r == '\uFEFF' })
	if strings.ContainsRune(value, '_') {
		return 0
	}
	if len(value) > 2 && value[0] == '0' && strings.ContainsRune("xXbBoO", rune(value[1])) {
		number, _ := strconv.ParseUint(value, 0, 64)
		return float64(number)
	}
	if strings.ContainsAny(value, "xXpP") {
		return 0
	}
	number, _ := strconv.ParseFloat(value, 64)
	return number
}

func unwrapBrowserSingleArray(value any) any {
	for items, ok := value.([]any); ok && len(items) == 1; items, ok = value.([]any) {
		value = items[0]
	}
	return value
}

func browserRedBagCopiesTagIndex(value any) int {
	// The original collector selects the tag by the JavaScript object key for business_type.
	switch unwrapBrowserSingleArray(value) {
	case float64(2), "2":
		return 2
	case float64(3), "3":
		return 3
	default:
		return -1
	}
}

func browserRedBagCopies(tag json.RawMessage) (int64, bool) {
	var value any
	if json.Unmarshal(tag, &value) != nil {
		return 0, false
	}
	var label string
	switch value := unwrapBrowserSingleArray(value).(type) {
	case string:
		label = value
	case float64:
		if value == 0 {
			return 0, true
		}
		// JSON formats finite numbers with ECMAScript's decimal and exponent cutoffs.
		number, _ := json.Marshal(value)
		label = string(number)
	default:
		return 0, false
	}
	label = strings.TrimLeftFunc(label, func(r rune) bool { return unicode.IsSpace(r) || r == '\uFEFF' })
	label, _ = strings.CutPrefix(label, "+")
	base := 10
	if strings.HasPrefix(label, "0x") || strings.HasPrefix(label, "0X") {
		base, label = 16, label[2:]
	}
	end := strings.IndexFunc(label, func(r rune) bool {
		return !(r >= '0' && r <= '9' || base == 16 && (r >= 'a' && r <= 'f' || r >= 'A' && r <= 'F'))
	})
	if end >= 0 {
		label = label[:end]
	}
	copies, err := strconv.ParseInt(label, base, 64)
	return copies, err == nil && copies <= (1<<53)-1
}
