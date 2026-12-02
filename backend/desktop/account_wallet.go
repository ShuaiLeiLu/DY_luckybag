package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"net/http"
	"strconv"
	"strings"
	"time"

	"github.com/mxschmitt/playwright-go"
)

const accountWalletURL = liveHome + "webcast/wallet/info/" + liveBrowserQuery
const accountBackpackURL = liveHome + "webcast/props/mine/" + liveBrowserQuery

var errWalletUnavailable = errors.New("account wallet response unavailable")
var errWalletSession = errors.New("account wallet session unavailable")
var errBrowserRequestRateLimited = fmt.Errorf("%w: browser context request rate limited", errWalletUnavailable)
var errBackpackUnavailable = errors.New("account backpack response unavailable")

func readAccountInventoryResponse(request playwright.APIRequestContext, endpoint string, maxBytes int) ([]byte, error) {
	response, err := request.Get(endpoint, playwright.APIRequestContextGetOptions{
		Timeout:      playwright.Float(6_000),
		MaxRedirects: playwright.Int(0),
	})
	if err != nil {
		return nil, errWalletUnavailable
	}
	defer response.Dispose()
	switch response.Status() {
	case http.StatusUnauthorized, http.StatusForbidden:
		return nil, errWalletSession
	case http.StatusTooManyRequests:
		return nil, errBrowserRequestRateLimited
	case http.StatusOK:
	default:
		return nil, errWalletUnavailable
	}
	body, err := response.Body()
	if err != nil || len(body) > maxBytes {
		return nil, errWalletUnavailable
	}
	return body, nil
}

func readAccountInventoryHTTP(ctx context.Context, cookieHeader, endpoint string, maxBytes int64) ([]byte, error) {
	if ctx.Err() != nil {
		return nil, ctx.Err()
	}
	if strings.TrimSpace(cookieHeader) == "" {
		return nil, errWalletSession
	}
	callCtx, cancel := context.WithTimeout(ctx, 10*time.Second)
	defer cancel()
	request, err := http.NewRequestWithContext(callCtx, http.MethodGet, endpoint, nil)
	if err != nil {
		return nil, errWalletUnavailable
	}
	for name, value := range collectionCookieAccountHeaders(cookieHeader) {
		request.Header.Set(name, value)
	}
	response, err := collectionCookieHTTPClient.Do(request)
	if err != nil {
		return nil, errWalletUnavailable
	}
	defer response.Body.Close()
	switch response.StatusCode {
	case http.StatusUnauthorized, http.StatusForbidden:
		return nil, errWalletSession
	case http.StatusTooManyRequests:
		return nil, errBrowserRequestRateLimited
	case http.StatusOK:
	default:
		return nil, errWalletUnavailable
	}
	body, err := io.ReadAll(io.LimitReader(response.Body, maxBytes+1))
	if err != nil || int64(len(body)) > maxBytes {
		return nil, errWalletUnavailable
	}
	return body, nil
}

func decodeWalletBalance(body []byte, includeBackpack bool) (string, error) {
	var reply struct {
		StatusCode json.RawMessage `json:"status_code"`
		Data       struct {
			Diamond json.RawMessage `json:"diamond"`
		} `json:"data"`
	}
	if json.Unmarshal(body, &reply) != nil {
		return "", errWalletUnavailable
	}
	combinedSuccess := includeBackpack && (string(reply.StatusCode) == `"0"` || string(reply.StatusCode) == "false")
	if !combinedSuccess {
		var code *int
		if json.Unmarshal(reply.StatusCode, &code) != nil || code == nil || *code != 0 {
			return "", errWalletUnavailable
		}
	}
	raw := reply.Data.Diamond
	if diamonds := browserLotteryCount(raw); diamonds != nil {
		return strconv.FormatInt(*diamonds, 10), nil
	}
	if !includeBackpack {
		return "", errWalletUnavailable
	}
	if string(raw) == "true" {
		return "1", nil
	}
	var amounts []json.RawMessage
	if json.Unmarshal(raw, &amounts) == nil && len(amounts) == 1 {
		raw = amounts[0]
	}
	var text string
	if json.Unmarshal(raw, &text) == nil {
		raw = json.RawMessage(strings.TrimSpace(text))
	}
	var number json.Number
	if json.Unmarshal(raw, &number) != nil {
		return "0", nil
	}
	if value, err := number.Float64(); err != nil || math.IsNaN(value) || math.IsInf(value, 0) {
		return "0", nil
	}
	return number.String(), nil
}

func readWalletBalance(request playwright.APIRequestContext, endpoint string, includeBackpack bool) (string, error) {
	body, err := readAccountInventoryResponse(request, endpoint, 64<<10)
	if err != nil {
		return "", err
	}
	return decodeWalletBalance(body, includeBackpack)
}

func readWalletBalanceHTTP(ctx context.Context, cookieHeader, endpoint string, includeBackpack bool) (string, error) {
	body, err := readAccountInventoryHTTP(ctx, cookieHeader, endpoint, 64<<10)
	if err != nil {
		return "", err
	}
	return decodeWalletBalance(body, includeBackpack)
}

func readBackpackGiftsHTTP(ctx context.Context, cookieHeader, endpoint string) ([]accountBackpackGift, error) {
	body, err := readAccountInventoryHTTP(ctx, cookieHeader, endpoint, 1<<20)
	if errors.Is(err, errWalletSession) {
		return nil, err
	}
	if err != nil {
		return nil, errBackpackUnavailable
	}
	return decodeBackpackGifts(body, time.Now().Unix())
}

type accountBackpackGift struct {
	Key         string  `json:"key"`
	Name        string  `json:"name"`
	Count       string  `json:"count"`
	DiamondCost string  `json:"diamondCount,omitempty"`
	PropDefID   string  `json:"propDefId,omitempty"`
	GiftID      string  `json:"giftId,omitempty"`
	NextExpire  float64 `json:"nextExpire,omitempty"`
}

func readBackpackGifts(request playwright.APIRequestContext, endpoint string) ([]accountBackpackGift, error) {
	body, err := readAccountInventoryResponse(request, endpoint, 1<<20)
	if errors.Is(err, errWalletSession) {
		return nil, err
	}
	if err != nil {
		return nil, errBackpackUnavailable
	}
	return decodeBackpackGifts(body, time.Now().Unix())
}

func decodeBackpackGifts(body []byte, now int64) ([]accountBackpackGift, error) {
	var reply struct {
		StatusCode *int            `json:"status_code"`
		Props      json.RawMessage `json:"prop_lists"`
		Data       struct {
			Props    json.RawMessage `json:"prop_lists"`
			PropList json.RawMessage `json:"prop_list"`
		} `json:"data"`
	}
	if json.Unmarshal(body, &reply) != nil || reply.StatusCode == nil || *reply.StatusCode != 0 {
		return nil, errBackpackUnavailable
	}
	props := reply.Data.Props
	if len(props) == 0 || string(props) == "null" {
		props = reply.Data.PropList
	}
	if len(props) == 0 || string(props) == "null" {
		props = reply.Props
	}
	gifts := make([]accountBackpackGift, 0)
	var items []json.RawMessage
	if json.Unmarshal(props, &items) != nil {
		return gifts, nil
	}
	for index, raw := range items {
		var item struct {
			PropID      json.RawMessage `json:"prop_id"`
			PropDefID   json.RawMessage `json:"prop_def_id"`
			Name        json.RawMessage `json:"name"`
			Description json.RawMessage `json:"description"`
			Count       json.RawMessage `json:"count"`
			NextExpire  json.RawMessage `json:"next_expire"`
			Gift        struct {
				ID       json.RawMessage `json:"id"`
				Name     json.RawMessage `json:"name"`
				Diamonds json.RawMessage `json:"diamond_count"`
			} `json:"gift"`
		}
		if json.Unmarshal(raw, &item) != nil {
			continue
		}
		count, expires := backpackNumber(item.Count), backpackNumber(item.NextExpire)
		if count <= 0 || (expires != 0 && expires <= float64(now)) {
			continue
		}
		gift := accountBackpackGift{
			Name: "未知道具", Count: strconv.FormatFloat(count, 'f', -1, 64),
			PropDefID: backpackItemID(item.PropDefID), GiftID: backpackItemID(item.Gift.ID), NextExpire: expires,
		}
		for _, value := range []json.RawMessage{item.Name, item.Gift.Name, item.Description} {
			var name string
			_ = json.Unmarshal(value, &name)
			if name == "" && backpackNumber(value) != 0 && len(value) > 0 && value[0] != '"' {
				name = string(value)
			}
			if name != "" {
				gift.Name = strings.TrimSpace(name)
				break
			}
		}
		gift.Key = backpackItemID(item.PropID)
		if gift.Key == "" {
			gift.Key = gift.PropDefID
		}
		if gift.Key == "" {
			gift.Key = gift.Name + "-" + strconv.Itoa(index)
		}
		var unit json.Number
		if json.Unmarshal(item.Gift.Diamonds, &unit) == nil {
			if cost, err := unit.Float64(); err == nil && cost >= 0 {
				gift.DiamondCost = unit.String()
			}
		}
		gifts = append(gifts, gift)
	}
	return gifts, nil
}

func backpackItemID(raw json.RawMessage) string {
	var id string
	if json.Unmarshal(raw, &id) == nil {
		return id
	}
	var number json.Number
	if json.Unmarshal(raw, &number) == nil {
		if value, err := number.Float64(); err == nil && value != 0 {
			return number.String()
		}
	}
	return ""
}

func backpackNumber(raw json.RawMessage) float64 {
	if string(raw) == "true" {
		return 1
	}
	var number json.Number
	if json.Unmarshal(raw, &number) == nil {
		if value, err := number.Float64(); err == nil && !math.IsNaN(value) && !math.IsInf(value, 0) {
			return value
		}
	}
	return 0
}

func (workspace *Workspace) ReadAccountWallet(ctx context.Context, windowID int64) apiResponse {
	return workspace.readAccountInventory(ctx, windowID, false)
}

func (workspace *Workspace) ReadAccountBackpack(ctx context.Context, windowID int64) apiResponse {
	return workspace.readAccountInventory(ctx, windowID, true)
}

func (workspace *Workspace) readAccountInventory(ctx context.Context, windowID int64, includeGifts bool) apiResponse {
	directory, token, result := workspace.ownedBrowserDirectory(ctx, windowID)
	if result.Code != 200 {
		return result
	}
	check := workspace.browserSessionCheck(ctx, token)
	var balance string
	var gifts []accountBackpackGift
	var err error
	if bitID, isBit := parseBitBrowserDirectory(directory); isBit {
		// 1:1 with 2.0.10: read cookie via BitBrowser /browser/detail and query Douyin via pure HTTP (zero browser windows opened).
		cookieHeader, empty, malformed, detailErr := workspace.ensureBitBrowserManager().windowDetailCookie(ctx, bitID)
		switch {
		case detailErr != nil:
			err = detailErr
		case empty || malformed || strings.TrimSpace(cookieHeader) == "":
			err = errWalletSession
		default:
			balance, err = readWalletBalanceHTTP(ctx, cookieHeader, accountWalletURL, includeGifts)
			if sessionErr := check(); sessionErr != nil {
				err = sessionErr
			}
			if err == nil && includeGifts {
				gifts, err = readBackpackGiftsHTTP(ctx, cookieHeader, accountBackpackURL)
				if sessionErr := check(); sessionErr != nil {
					err = sessionErr
				}
			}
		}
	} else {
		err = workspace.browsers.useProfile(directory, true, check, func(profile *browserProfile) error {
			browser, _, err := workspace.browsers.browserForProfile(directory, profile, check)
			if err != nil {
				return err
			}
			balance, err = readWalletBalance(browser.context.Request(), accountWalletURL, includeGifts)
			if sessionErr := check(); sessionErr != nil {
				return sessionErr
			}
			if err == nil && includeGifts {
				gifts, err = readBackpackGifts(browser.context.Request(), accountBackpackURL)
				if sessionErr := check(); sessionErr != nil {
					return sessionErr
				}
			}
			return err
		})
	}
	switch {
	case err == nil:
		if balance != "" {
			raw, _ := json.Marshal(map[string]any{"windowId": windowID, "diamonds": balance})
			_ = workspace.requestWithToken(ctx, "POST", "/api/browser/updateWallet", "application/json", bytes.NewReader(raw), 3*time.Second, token)
		}
		response := map[string]any{"diamonds": balance}
		if includeGifts {
			response["gifts"] = gifts
		}
		data, _ := json.Marshal(response)
		return apiResponse{Code: 200, Data: data}
	case errors.Is(err, errWalletSession):
		return apiResponse{Code: 422, Message: "抖音会话不可用，请检查该账号的独立浏览器登录状态"}
	case errors.Is(err, errWalletUnavailable):
		return apiResponse{Code: 502, Message: "钱包未返回可确认的钻石余额"}
	case errors.Is(err, errBackpackUnavailable):
		return apiResponse{Code: 502, Message: "礼物背包查询失败"}
	default:
		return browserOpenResponse(err)
	}
}
