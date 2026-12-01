package main

import "testing"

func TestReadLiveTaskAccounts(t *testing.T) {
	accounts, ok := readLiveTaskAccounts([]any{
		map[string]any{"windowId": float64(101), "templateId": float64(7)},
		map[string]any{"windowId": "102", "templateId": "8"},
	})
	if !ok || len(accounts) != 2 {
		t.Fatalf("readLiveTaskAccounts() = %#v, %v", accounts, ok)
	}
	if accounts[0] != (liveTaskAccount{WindowID: 101, TemplateID: 7}) ||
		accounts[1] != (liveTaskAccount{WindowID: 102, TemplateID: 8}) {
		t.Fatalf("accounts = %#v", accounts)
	}
	if windows := liveTaskAccountWindows(accounts); len(windows) != 2 || windows[0] != 101 || windows[1] != 102 {
		t.Fatalf("windows = %#v", windows)
	}
}

func TestReadLiveTaskAccountsRejectsInvalidInput(t *testing.T) {
	for name, value := range map[string]any{
		"empty":        []any{},
		"not list":     map[string]any{"windowId": 101},
		"missing id":   []any{map[string]any{"templateId": 7}},
		"duplicate":    []any{map[string]any{"windowId": 101, "templateId": 7}, map[string]any{"windowId": 101, "templateId": 8}},
		"bad id":       []any{map[string]any{"windowId": "abc", "templateId": 7}},
		"bad template": []any{map[string]any{"windowId": 101, "templateId": "abc"}},
	} {
		t.Run(name, func(t *testing.T) {
			if accounts, ok := readLiveTaskAccounts(value); ok || accounts != nil {
				t.Fatalf("readLiveTaskAccounts() = %#v, %v", accounts, ok)
			}
		})
	}
}
