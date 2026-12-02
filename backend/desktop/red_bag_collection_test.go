package main

import (
	"encoding/json"
	"fmt"
	"testing"
)

func TestRedBagStringSendTime(t *testing.T) {
	const id = "90071992547409931509"
	const end = 1700000180
	rows := []json.RawMessage{json.RawMessage(`{"box_id_str":"90071992547409931509","send_time":"1700000000123","delay_time":180,"diamond_count":108,"title":"钻石红包","business_type":2,"biz_extra":"{\"tags\":[\"first\",\"second\",\"18份\"]}"}`)}

	collected := collectBrowserRedBagRows(rows, "1001", "1002", 1700000060, nil)
	if len(collected) != 1 || collected[0].RedBagID != id || collected[0].EndTime != end {
		t.Fatalf("integer string was not retained as the same red packet: %+v", collected)
	}
	if match, subtype := matchBrowserRedBag(rows, id, end, 1700000060); !match || subtype != "common_diamond" {
		t.Fatalf("string timestamp did not match the collected packet: %t, %q", match, subtype)
	}
}

func TestMatchBrowserRedBagRejectsTwoActivePackets(t *testing.T) {
	const target = "9500111122220345"
	const other = "9500111122220346"
	const end = 1700000180
	const since = 1700000060
	row := func(id string) json.RawMessage {
		return json.RawMessage(fmt.Sprintf(`{"box_id_str":%q,"send_time":1700000000000,"delay_time":180,"diamond_count":21,"title":"钻石红包","business_type":2,"biz_extra":"{\"tags\":[\"first\",\"second\",\"2份\"]}"}`, id))
	}
	for _, rows := range [][]json.RawMessage{{row(target), row(other)}, {row(other), row(target)}} {
		if ok, subtype := matchBrowserRedBag(rows, target, end, since); ok || subtype != "" {
			t.Fatalf("ambiguous packets matched: %t, %q", ok, subtype)
		}
	}
	if ok, subtype := matchBrowserRedBag([]json.RawMessage{row(target)}, target, end, since); !ok || subtype != "common_diamond" {
		t.Fatalf("unique packet did not match: %t, %q", ok, subtype)
	}
}

func TestRedBagNumericActivityIdentity(t *testing.T) {
	const end = 1700000180
	const minimum = 1700000060
	row := func(id string, prize int) json.RawMessage {
		const tags = `{"tags":["first","second","13份"]}`
		return json.RawMessage(fmt.Sprintf(
			`{"box_id_str":%s,"box_id":2400,"send_time":1700000000123,"delay_time":180,"diamond_count":%d,"title":"钻石红包","business_type":2,"biz_extra":%q}`,
			id, prize, tags,
		))
	}
	for _, sample := range []struct {
		name, wire, id string
	}{
		{"original positive integer", "9007199254740711", "9007199254740711"},
		{"integer above float precision", "90071992547409931777", "90071992547409931777"},
		{"string leading zeros stay significant", `"00003555"`, "00003555"},
		{"numeric zero", "0", ""},
		{"numeric negative", "-9", ""},
		{"fraction", "1.5", ""},
		{"scientific notation", "1e3", ""},
		{"null with different fallback field", "null", ""},
		{"array", "[321]", ""},
		{"boolean", "true", ""},
	} {
		t.Run(sample.name, func(t *testing.T) {
			rows := []json.RawMessage{row(sample.wire, 98)}
			collected := collectBrowserRedBagRows(rows, "1001", "1002", minimum, nil)
			if sample.id == "" {
				if len(collected) != 0 {
					t.Fatalf("unexpected activity from %s: %+v", sample.wire, collected)
				}
				if ok, _ := matchBrowserRedBag(rows, "2400", end, minimum); ok {
					t.Fatal("took activity identity from the fallback field")
				}
				return
			}
			if len(collected) != 1 || collected[0].RedBagID != sample.id {
				t.Fatalf("expected exact decimal identity %s, got %+v", sample.id, collected)
			}
			if ok, subtype := matchBrowserRedBag(rows, sample.id, end, minimum); !ok || subtype != "common_diamond" {
				t.Fatalf("same activity did not match: %t, %q", ok, subtype)
			}
			if ok, _ := matchBrowserRedBag(rows, sample.id, end+1, minimum); ok {
				t.Fatal("same identifier incorrectly matched a different deadline")
			}
		})
	}

	both := []json.RawMessage{row("9007199254740711", 98), row(`"9007199254740711"`, 104)}
	collected := collectBrowserRedBagRows(both, "1001", "1002", minimum, nil)
	if len(collected) != 1 || collected[0].PrizeCount != 98 {
		t.Fatalf("expected one activity with the first record's values, got %+v", collected)
	}
}

func TestRedBagCollectionUsesCalculatedDeadline(t *testing.T) {
	const (
		id           = "90071992547409931506"
		minimumEnd   = 1700000060
		drawDeadline = 1700000180
	)
	for _, sample := range []struct {
		name, delay string
		sentMillis  int64
		wantEnd     int64
	}{
		{"positive delay", `,"delay_time":180`, 1700000000123, drawDeadline},
		{"future send with zero delay", `,"delay_time":0`, 1700000180123, drawDeadline},
		{"future send with missing delay", "", 1700000180123, drawDeadline},
		{"future send with negative delay", `,"delay_time":-3`, 1700000183123, drawDeadline},
		{"deadline at intake boundary", `,"delay_time":0`, 1700000060999, minimumEnd},
		{"zero delay with expired deadline", `,"delay_time":0`, 1699999999000, 0},
		{"negative delay takes deadline below threshold", `,"delay_time":-3`, 1700000061000, 0},
		{"positive delay overflows", `,"delay_time":9223372036854775807`, 1700000000000, 0},
	} {
		t.Run(sample.name, func(t *testing.T) {
			const tags = `{"tags":["first","second","13份"]}`
			wire := fmt.Sprintf(`{"box_id_str":%q,"send_time":%d,"title":"钻石红包","business_type":2,"diamond_count":98,"biz_extra":%q%s}`, id, sample.sentMillis, tags, sample.delay)
			rows := []json.RawMessage{json.RawMessage(wire)}
			captured := collectBrowserRedBagRows(rows, "1001", "1002", minimumEnd, nil)
			if sample.wantEnd == 0 {
				if len(captured) != 0 {
					t.Fatalf("unexpected collection record: %+v", captured)
				}
				if matched, _ := matchBrowserRedBag(rows, id, drawDeadline, minimumEnd); matched {
					t.Fatal("accepted missing or expired deadline")
				}
				return
			}
			if len(captured) != 1 || captured[0].RedBagID != id || captured[0].EndTime != sample.wantEnd {
				t.Fatalf("expected activity %s at %d, got %+v", id, sample.wantEnd, captured)
			}
			if matched, subtype := matchBrowserRedBag(rows, id, sample.wantEnd, minimumEnd); !matched || subtype != "common_diamond" {
				t.Fatalf("could not confirm same red packet at %d: %v, %q", sample.wantEnd, matched, subtype)
			}
			if matched, _ := matchBrowserRedBag(rows, id, sample.wantEnd+1, minimumEnd); matched {
				t.Fatal("accepted a conflicting deadline")
			}
		})
	}
}

func TestRedBagCollectionPrizeCountWireFormat(t *testing.T) {
	const id = "90071992547409931654"
	const end = 1700000180
	const tags = `{"tags":["first","second","13份","27份"]}`
	for _, sample := range []struct {
		name, field    string
		prize, average int64
		valid          bool
	}{
		{"integer", `,"diamond_count":101`, 101, 8, true},
		{"integer string", `,"diamond_count":"101"`, 101, 8, true},
		{"zero", `,"diamond_count":0`, 0, 0, true},
		{"null", `,"diamond_count":null`, 0, 0, true},
		{"missing", "", 0, 0, true},
		{"malformed", `,"diamond_count":"bad"`, 0, 0, false},
		{"fraction", `,"diamond_count":3.5`, 0, 0, false},
		{"negative", `,"diamond_count":-1`, 0, 0, false},
		{"out of range", `,"diamond_count":"9223372036854775808"`, 0, 0, false},
	} {
		t.Run(sample.name, func(t *testing.T) {
			raw := fmt.Sprintf(
				`{"box_id_str":%q,"send_time":1700000000123,"delay_time":180,"title":"钻石红包","business_type":2,"biz_extra":%q%s}`,
				id, tags, sample.field,
			)
			rows := []json.RawMessage{json.RawMessage(raw)}
			got := collectBrowserRedBagRows(rows, "1001", "1002", 1700000060, nil)
			if !sample.valid {
				if len(got) != 0 {
					t.Fatalf("expected no record, got %+v", got)
				}
				return
			}
			if len(got) != 1 || got[0].RedBagID != id || got[0].EndTime != end ||
				got[0].PrizeCount != sample.prize || got[0].CopiesCount == nil || *got[0].CopiesCount != 13 ||
				got[0].AverageDiamond == nil || *got[0].AverageDiamond != float64(sample.average) {
				t.Fatalf("expected prize %d, 13 copies and average %d, got %+v", sample.prize, sample.average, got)
			}
			if matched, subtype := matchBrowserRedBag(rows, id, end, 1700000060); !matched || subtype != "common_diamond" {
				t.Fatalf("expected a match for the same red packet, got %v %q", matched, subtype)
			}
		})
	}
}

func TestRedBagCollectionRejectsMalformedDetailResponse(t *testing.T) {
	row := func(id string, title, extra string, delay int) json.RawMessage {
		return json.RawMessage(fmt.Sprintf(
			`{"box_id_str":%q,"send_time":1700000000000,"delay_time":%d,"diamond_count":108,"title":%q,"business_type":2,"biz_extra":%q}`,
			id, delay, title, extra,
		))
	}
	const normal = `{"tags":["first","second","13份","27份"]}`
	for _, test := range []struct {
		name string
		row  json.RawMessage
		want int
	}{
		{"missing tags", row("1020", "钻石红包", `{}`, 180), 0},
		{"null tags", row("1020", "礼物红包", `{"tags":null}`, 180), 0},
		{"empty tags", row("1020", "钻石红包", `{"tags":[]}`, 180), 3},
		{"null tag", row("1020", "钻石红包", `{"tags":["first","second",null]}`, 180), 3},
		{"unsupported tab", row("1020", "钻石红包", `{"box_tab_type":77}`, 180), 2},
		{"unknown title", row("1020", "其他红包", `{}`, 180), 2},
		{"malformed JSON", row("1020", "其他红包", `{`, 180), 0},
		{"missing tags on short activity", row("1020", "钻石红包", `{}`, 25), 0},
		{"missing tags on duplicate", row("1019", "钻石红包", `{}`, 180), 0},
		{"missing tags and blank tab", row("1020", "钻石红包", `{"box_tab_type":""}`, 180), 0},
		{"null activity", json.RawMessage(`null`), 0},
		{"unexpected metadata value", json.RawMessage(`{"title":"钻石红包","biz_extra":{}}`), 0},
	} {
		t.Run(test.name, func(t *testing.T) {
			rows := []json.RawMessage{
				row("1019", "钻石红包", normal, 180),
				test.row,
				row("1021", "钻石红包", normal, 180),
			}
			if got := collectBrowserRedBagRows(rows, "1001", "1002", 1700000060, nil); len(got) != test.want {
				t.Fatalf("got %d records, want %d", len(got), test.want)
			}
		})
	}
}

func TestRedBagCollectionUsesBusinessTypeForCopies(t *testing.T) {
	tests := []struct {
		name, title, businessType, subtype string
		copies, average                    int64
	}{
		{"diamond field 2", "钻石红包", `,"business_type":2`, "common_diamond", 13, 8},
		{"diamond field 3", "钻石红包", `,"business_type":3`, "common_diamond", 27, 4},
		{"gift field 2", "礼物红包", `,"business_type":2`, "common_gift", 13, 8},
		{"gift field 3 as text", "礼物红包", `,"business_type":"3"`, "common_gift", 27, 4},
		{"numeric array key", "礼物红包", `,"business_type":[2]`, "common_gift", 13, 8},
		{"unknown key", "钻石红包", `,"business_type":1`, "common_diamond", 0, 0},
		{"different text key", "礼物红包", `,"business_type":"02"`, "common_gift", 0, 0},
		{"missing key", "钻石红包", "", "common_diamond", 0, 0},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			wire := fmt.Sprintf(`{"box_id_str":"1003","send_time":1700000000000,"delay_time":180,"diamond_count":108,"title":%q,"biz_extra":%q%s}`,
				test.title, `{"tags":["first","second","13份","27份"]}`, test.businessType)
			var bag browserRedBag
			if err := json.Unmarshal([]byte(wire), &bag); err != nil {
				t.Fatal(err)
			}
			record, err := bag.collectionRecord("1001", "1002", 1700000060)
			if err != nil || record == nil || record.SubType != test.subtype {
				t.Fatalf("expected %s, got %+v (%v)", test.subtype, record, err)
			}
			if test.copies == 0 {
				if record.CopiesCount != nil || record.AverageDiamond != nil {
					t.Fatalf("expected unknown copy metrics, got %+v", record)
				}
			} else if record.CopiesCount == nil || *record.CopiesCount != test.copies ||
				record.AverageDiamond == nil || *record.AverageDiamond != float64(test.average) {
				t.Fatalf("expected copies %d and average %d, got %+v", test.copies, test.average, record)
			}
		})
	}
}

func TestRedBagCollectionCopyTagShapes(t *testing.T) {
	for _, sample := range []struct {
		name, tag string
		copies    int64
		average   float64
		known     bool
	}{
		{"integer tag", "13", 13, 8, true},
		{"word after count", `"13份"`, 13, 8, true},
		{"wrapped integer tag", "[13]", 13, 8, true},
		{"wrapped text tag", `["13份"]`, 13, 8, true},
		{"fractional number", "2.5", 2, 49, true},
		{"scientific number as rendered by JavaScript", "1e21", 1, 98, true},
		{"integer below the exponent cutoff", "1000000", 1_000_000, 0, true},
		{"empty array", "[]", 0, 0, false},
		{"null item", "null", 0, 0, false},
		{"negative value", `"-13份"`, 0, 0, false},
	} {
		t.Run(sample.name, func(t *testing.T) {
			extra := `{"tags":["first","second",` + sample.tag + `]}`
			wire := fmt.Sprintf(`{"box_id_str":"1003","send_time":1700000000000,"delay_time":180,"diamond_count":98,"title":"钻石红包","business_type":2,"biz_extra":%q}`, extra)
			records := collectBrowserRedBagRows([]json.RawMessage{json.RawMessage(wire)}, "1001", "1002", 1700000060, nil)
			if len(records) != 1 || records[0].RedBagID != "1003" {
				t.Fatalf("expected the original activity, got %+v", records)
			}
			record := records[0]
			if !sample.known {
				if record.CopiesCount != nil || record.AverageDiamond != nil {
					t.Fatalf("got metrics for an unknown count: %+v", record)
				}
				return
			}
			if record.CopiesCount == nil || *record.CopiesCount != sample.copies ||
				record.AverageDiamond == nil || *record.AverageDiamond != sample.average {
				t.Fatalf("expected copies %d and average %g, got %+v", sample.copies, sample.average, record)
			}
		})
	}
}
