package main

type liveTaskAccount struct {
	WindowID   int64 `json:"windowId"`
	TemplateID int64 `json:"templateId"`
}

func readLiveTaskAccounts(value any) ([]liveTaskAccount, bool) {
	list, ok := value.([]any)
	if !ok || len(list) == 0 {
		return nil, false
	}
	accounts := make([]liveTaskAccount, 0, len(list))
	seen := make(map[int64]bool, len(list))
	for _, item := range list {
		object, ok := item.(map[string]any)
		if !ok {
			return nil, false
		}
		windowID, windowOK := readID(object["windowId"])
		if !windowOK || seen[windowID] {
			return nil, false
		}
		var templateID int64
		if object["templateId"] != nil {
			var templateOK bool
			templateID, templateOK = readID(object["templateId"])
			if !templateOK {
				return nil, false
			}
		}
		seen[windowID] = true
		accounts = append(accounts, liveTaskAccount{WindowID: windowID, TemplateID: templateID})
	}
	return accounts, true
}

func liveTaskAccountsForTemplate(windows []int64, templateID int64) []liveTaskAccount {
	accounts := make([]liveTaskAccount, 0, len(windows))
	for _, windowID := range windows {
		accounts = append(accounts, liveTaskAccount{WindowID: windowID, TemplateID: templateID})
	}
	return accounts
}

func liveTaskAccountWindows(accounts []liveTaskAccount) []int64 {
	windows := make([]int64, 0, len(accounts))
	for _, account := range accounts {
		windows = append(windows, account.WindowID)
	}
	return windows
}
