package main

import (
	"encoding/json"
	"testing"
)

func TestReadWindowArrangementIncludesOffsets(t *testing.T) {
	arrangement := readWindowArrangement(json.RawMessage(`{
		"windowAutoArrangeEnabled": true,
		"windowBoundsConfig": {
			"startX": 10,
			"startY": 20,
			"width": 500,
			"height": 400,
			"col": 3,
			"spaceX": 6,
			"spaceY": 7,
			"offsetX": 30,
			"offsetY": 40,
			"orderBy": "desc"
		}
	}`))
	if !arrangement.enabled || !arrangement.descending {
		t.Fatalf("arrangement flags = enabled %v descending %v", arrangement.enabled, arrangement.descending)
	}
	if arrangement.x != 10 || arrangement.y != 20 || arrangement.width != 500 || arrangement.height != 400 {
		t.Fatalf("arrangement bounds = %+v", arrangement)
	}
	if arrangement.columns != 3 || arrangement.spacingX != 6 || arrangement.spacingY != 7 {
		t.Fatalf("arrangement grid = %+v", arrangement)
	}
	if arrangement.offsetX != 30 || arrangement.offsetY != 40 {
		t.Fatalf("arrangement offsets = %+v", arrangement)
	}
}

func TestWindowArrangementInputMatchesOriginalDefaults(t *testing.T) {
	arrangement := (windowArrangementInput{Mode: "box"}).arrangement()
	if arrangement.width != 431 || arrangement.height != 378 || arrangement.columns != 5 {
		t.Fatalf("default dimensions = %+v", arrangement)
	}
	if arrangement.offsetX != 20 || arrangement.offsetY != 20 {
		t.Fatalf("default offsets = %+v", arrangement)
	}
	if arrangement.spacingX != 5 || arrangement.spacingY != 5 || arrangement.descending {
		t.Fatalf("default grid/order = %+v", arrangement)
	}
}

func TestWindowArrangementInputIncludesSelectedWindowIDs(t *testing.T) {
	var input windowArrangementInput
	if err := json.Unmarshal([]byte(`{"mode":"box","ids":[101,102]}`), &input); err != nil {
		t.Fatal(err)
	}
	if len(input.IDs) != 2 || input.IDs[0] != 101 || input.IDs[1] != 102 {
		t.Fatalf("selected ids = %v", input.IDs)
	}
}

func TestWindowArrangementSelectedFiltersManualIDs(t *testing.T) {
	selected := map[int64]struct{}{101: {}}
	if !windowArrangementSelected(selected, 101, true) {
		t.Fatal("selected window was excluded")
	}
	if windowArrangementSelected(selected, 102, true) {
		t.Fatal("unselected window was included")
	}
	if windowArrangementSelected(map[int64]struct{}{}, 101, true) {
		t.Fatal("empty selection arranged a window")
	}
	if !windowArrangementSelected(map[int64]struct{}{}, 101, false) {
		t.Fatal("automatic arrangement was restricted to selected windows")
	}
}

func TestDiagonalWindowPositionUsesOffsets(t *testing.T) {
	arrangement := windowArrangement{x: 100, y: 200, offsetX: 20, offsetY: 30}
	for index, want := range [][2]int{{100, 200}, {120, 230}, {140, 260}} {
		left, top := diagonalWindowPosition(arrangement, index)
		if left != want[0] || top != want[1] {
			t.Fatalf("position %d = (%d,%d), want (%d,%d)", index, left, top, want[0], want[1])
		}
	}
}

func TestFlexableWindowBoundsTilesScreenGrid(t *testing.T) {
	arrangement := windowArrangement{x: 0, y: 0, spacingX: 5, spacingY: 5}
	l0, t0, w0, h0 := flexableWindowBounds(arrangement, 4, 0)
	l3, t3, w3, h3 := flexableWindowBounds(arrangement, 4, 3)
	if l0 != 0 || t0 != 0 || w0 != (1920-5)/2 || h0 != (1040-5)/2 {
		t.Fatalf("slot 0 = (%d,%d %dx%d)", l0, t0, w0, h0)
	}
	if l3 != w0+5 || t3 != h0+5 || w3 != w0 || h3 != h0 {
		t.Fatalf("slot 3 = (%d,%d %dx%d)", l3, t3, w3, h3)
	}
}
