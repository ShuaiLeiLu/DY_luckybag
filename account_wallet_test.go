package main

import (
	"errors"
	"fmt"
	"net/http"
	"reflect"
	"testing"

	"github.com/mxschmitt/playwright-go"
)

func TestWalletBalanceWithOptionalBackpack(t *testing.T) {
	for _, sample := range []struct {
		name      string
		body      string
		backpack  bool
		want      string
		wantError bool
	}{
		{name: "standalone requires balance", body: `{"status_code":0,"data":{}}`, wantError: true},
		{name: "backpack without balance", body: `{"status_code":0,"data":{}}`, backpack: true, want: "0"},
		{name: "backpack with null balance", body: `{"status_code":0,"data":{"diamond":null}}`, backpack: true, want: "0"},
		{name: "backpack with null wallet data", body: `{"status_code":0,"data":null}`, backpack: true, want: "0"},
		{name: "backpack with exact balance", body: `{"status_code":0,"data":{"diamond":9007199254740993}}`, backpack: true, want: "9007199254740993"},
		{name: "backpack with original string success code", body: `{"status_code":"0","data":{"diamond":81}}`, backpack: true, want: "81"},
		{name: "backpack with original boolean success code", body: `{"status_code":false,"data":{"diamond":81}}`, backpack: true, want: "81"},
		{name: "backpack with original decimal", body: `{"status_code":0,"data":{"diamond":2.75}}`, backpack: true, want: "2.75"},
		{name: "backpack with original decimal string", body: `{"status_code":0,"data":{"diamond":"2.75"}}`, backpack: true, want: "2.75"},
		{name: "backpack with spaces around number", body: `{"status_code":0,"data":{"diamond":" 81 "}}`, backpack: true, want: "81"},
		{name: "backpack with original negative amount", body: `{"status_code":0,"data":{"diamond":-3}}`, backpack: true, want: "-3"},
		{name: "standalone uses integer balance contract", body: `{"status_code":0,"data":{"diamond":2.75}}`, wantError: true},
		{name: "standalone exact integer", body: `{"status_code":0,"data":{"diamond":9007199254740993}}`, want: "9007199254740993"},
		{name: "backpack with original invalid amount fallback", body: `{"status_code":0,"data":{"diamond":"x"}}`, backpack: true, want: "0"},
		{name: "backpack with original single balance in array", body: `{"status_code":0,"data":{"diamond":[81]}}`, backpack: true, want: "81"},
		{name: "backpack with original boolean amount", body: `{"status_code":0,"data":{"diamond":true}}`, backpack: true, want: "1"},
		{name: "standalone with invalid amount", body: `{"status_code":0,"data":{"diamond":"x"}}`, wantError: true},
		{name: "backpack with missing status", body: `{"data":{}}`, backpack: true, wantError: true},
		{name: "backpack without success", body: `{"status_code":10001,"data":{}}`, backpack: true, wantError: true},
	} {
		t.Run(sample.name, func(t *testing.T) {
			client := collectionDetailTestClient{get: func(string, ...playwright.APIRequestContextGetOptions) (playwright.APIResponse, error) {
				return collectionDetailTestResponse{status: http.StatusOK, body: sample.body}, nil
			}}
			got, err := readWalletBalance(client, accountWalletURL, sample.backpack)
			if got != sample.want || errors.Is(err, errWalletUnavailable) != sample.wantError || (!sample.wantError && err != nil) {
				t.Fatalf("got balance %q, error %v, want balance %q, wallet error %t", got, err, sample.want, sample.wantError)
			}
		})
	}
}

func TestDecodeBackpackGifts(t *testing.T) {
	const now = 1_800_000_000
	for _, sample := range []struct {
		name string
		body string
		want []accountBackpackGift
	}{
		{
			name: "nested gifts preserve order and hide expired and empty items",
			body: `{"status_code":0,"data":{"prop_lists":[
				{"name":"  礼物甲  ","count":2,"next_expire":1900000000,"gift":{"diamond_count":7}},
				{"name":"刚过期","count":3,"next_expire":"1800000000"},
				{"name":"负过期时间","count":1,"next_expire":-1},
				{"name":"零件","count":0},
				{"name":"异常数量","count":"NaN"},
				{"count":"4","next_expire":0,"gift":{"name":"礼物乙","diamond_count":"0"}},
				{"count":1.5,"description":"物品说明","gift":{"price":99}},
				{"count":1}
			]}}`,
			want: []accountBackpackGift{
				{Key: "礼物甲-0", Name: "礼物甲", Count: "2", DiamondCost: "7", NextExpire: 1900000000},
				{Key: "礼物乙-5", Name: "礼物乙", Count: "4", DiamondCost: "0"},
				{Key: "物品说明-6", Name: "物品说明", Count: "1.5"},
				{Key: "未知道具-7", Name: "未知道具", Count: "1"},
			},
		},
		{
			name: "decimal prices use the original diamond count field",
			body: `{"status_code":0,"data":{"prop_lists":[
				{"name":"数值单价","count":1,"gift":{"diamond_count":1.5}},
				{"name":"字符串单价","count":2,"gift":{"diamond_count":"2.75"}},
				{"name":"零单价","count":1,"gift":{"diamond_count":0}},
				{"name":"其他价格字段","count":1,"gift":{"price":9,"diamond_value":8}},
				{"name":"负单价","count":1,"gift":{"diamond_count":-1}}
			]}}`,
			want: []accountBackpackGift{
				{Key: "数值单价-0", Name: "数值单价", Count: "1", DiamondCost: "1.5"},
				{Key: "字符串单价-1", Name: "字符串单价", Count: "2", DiamondCost: "2.75"},
				{Key: "零单价-2", Name: "零单价", Count: "1", DiamondCost: "0"},
				{Key: "其他价格字段-3", Name: "其他价格字段", Count: "1"},
				{Key: "负单价-4", Name: "负单价", Count: "1"},
			},
		},
		{
			name: "preserve separate row and grouping identifiers with exact digits",
			body: `{"status_code":0,"data":{"prop_lists":[
				{"name":"同名","count":2,"prop_id":24,"prop_def_id":"90071992547409931","next_expire":"1900000000","gift":{"id":199,"diamond_count":9}},
				{"name":"同名","count":3,"prop_id":0,"prop_def_id":90071992547409932,"next_expire":"2d","gift":{"id":"199"}},
				{"name":"同名","count":1,"gift":{"id":"201"}}
			]}}`,
			want: []accountBackpackGift{
				{Key: "24", Name: "同名", Count: "2", DiamondCost: "9", PropDefID: "90071992547409931", GiftID: "199", NextExpire: 1900000000},
				{Key: "90071992547409932", Name: "同名", Count: "3", PropDefID: "90071992547409932", GiftID: "199"},
				{Key: "同名-2", Name: "同名", Count: "1", GiftID: "201"},
			},
		},
		{
			name: "root list when nested list is absent",
			body: `{"status_code":0,"data":{},"prop_lists":[{"name":"道具","count":true}]}`,
			want: []accountBackpackGift{{Key: "道具-0", Name: "道具", Count: "1"}},
		},
		{
			name: "nested empty list wins over root list",
			body: `{"status_code":0,"data":{"prop_lists":[]},"prop_lists":[{"name":"道具","count":2}]}`,
			want: []accountBackpackGift{},
		},
		{
			name: "success without readable gift list",
			body: `{"status_code":0,"data":{"gift_list":[{"name":"道具","count":2}]}}`,
			want: []accountBackpackGift{},
		},
	} {
		t.Run(sample.name, func(t *testing.T) {
			got, err := decodeBackpackGifts([]byte(sample.body), now)
			if err != nil || !reflect.DeepEqual(got, sample.want) {
				t.Fatalf("got %+v, %v; want %+v", got, err, sample.want)
			}
		})
	}
	for _, body := range []string{`{"status_code":1,"prop_lists":[]}`, `{"prop_lists":[]}`, `<html></html>`} {
		if _, err := decodeBackpackGifts([]byte(body), now); !errors.Is(err, errBackpackUnavailable) {
			t.Errorf("accepted an invalid backpack response: %s", body)
		}
	}
}

func TestDecodeBackpackListFieldPrecedence(t *testing.T) {
	row := func(id int) string { return fmt.Sprintf(`[{"prop_id":%d,"name":"礼物","count":1}]`, id) }
	nestedPlural, nestedSingular, rootPlural, rootSingular := row(24), row(25), row(26), row(27)
	for _, sample := range []struct {
		name, fields, want string
	}{
		{"nested singular only", `"data":{"prop_list":` + nestedSingular + `}`, "25"},
		{"root singular only", `"prop_list":` + rootSingular, ""},
		{"all fields present", `"data":{"prop_lists":` + nestedPlural + `,"prop_list":` + nestedSingular + `},"prop_lists":` + rootPlural + `,"prop_list":` + rootSingular, "24"},
		{"nested singular before root plural", `"data":{"prop_list":` + nestedSingular + `},"prop_lists":` + rootPlural, "25"},
		{"root plural before root singular", `"prop_lists":` + rootPlural + `,"prop_list":` + rootSingular, "26"},
		{"empty nested plural remains empty", `"data":{"prop_lists":[],"prop_list":` + nestedSingular + `},"prop_lists":` + rootPlural, ""},
		{"non-array nested plural stops lookup", `"data":{"prop_lists":{"bad":true},"prop_list":` + nestedSingular + `},"prop_lists":` + rootPlural, ""},
		{"non-array nested fields stop lookup", `"data":{"prop_lists":"bad","prop_list":{"bad":true}},"prop_lists":` + rootPlural, ""},
		{"non-array root plural stops lookup", `"prop_lists":"bad","prop_list":` + rootSingular, ""},
		{"null nested plural uses nested singular", `"data":{"prop_lists":null,"prop_list":` + nestedSingular + `},"prop_lists":` + rootPlural, "25"},
		{"unrelated list fields", `"gift_list":` + rootSingular + `,"data":{"props":` + nestedSingular + `}`, ""},
	} {
		t.Run(sample.name, func(t *testing.T) {
			gifts, err := decodeBackpackGifts([]byte(`{"status_code":0,`+sample.fields+`}`), 1_800_000_000)
			if err != nil || (sample.want == "" && len(gifts) != 0) ||
				(sample.want != "" && (len(gifts) != 1 || gifts[0].Key != sample.want)) {
				t.Fatalf("got %+v, %v; expected gift key %q", gifts, err, sample.want)
			}
		})
	}
}
