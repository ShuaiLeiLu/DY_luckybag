package main

import (
	"cmp"
	"slices"
)

type localBagSyncSelection struct {
	id        int64
	target    string
	restCycle *int64
}

type localBagSyncFailure struct {
	TaskID  int64  `json:"taskId"`
	Code    int    `json:"code"`
	Message string `json:"message"`
}

func readLocalBagSyncSelections(input map[string]any) ([]localBagSyncSelection, bool, *localBagSyncFailure) {
	if input["tasks"] != nil {
		rows, ok := input["tasks"].([]any)
		if !ok || input["taskId"] != nil || input["target"] != nil || input["restCycle"] != nil {
			return nil, true, &localBagSyncFailure{Code: 400, Message: "请提供要同步的直播任务列表"}
		}
		seen := make(map[int64]int64, len(rows))
		selections := make([]localBagSyncSelection, 0, len(rows))
		for _, value := range rows {
			fields, _ := value.(map[string]any)
			id, ok := readID(fields["id"])
			if !ok {
				return nil, true, &localBagSyncFailure{Code: 400, Message: "直播任务编号无效"}
			}
			selection := localBagSyncSelection{id: id}
			var cycle int64
			if fields["restCycle"] != nil {
				cycle, ok = readID(fields["restCycle"])
				if !ok {
					return nil, true, &localBagSyncFailure{Code: 400, Message: "休息轮次无效"}
				}
				selection.target, selection.restCycle = "rest", &cycle
			}
			if prior, exists := seen[id]; exists {
				if prior != cycle {
					return nil, true, &localBagSyncFailure{Code: 400, Message: "同一任务的同步阶段不一致"}
				}
				continue
			}
			seen[id] = cycle
			selections = append(selections, selection)
		}
		slices.SortFunc(selections, func(left, right localBagSyncSelection) int { return cmp.Compare(left.id, right.id) })
		return selections, true, nil
	}
	target, _ := input["target"].(string)
	if input["target"] != nil && target != "main" && target != "rest" {
		return nil, false, &localBagSyncFailure{Code: 400, Message: "请选择要同步的主任务或临时任务"}
	}
	id, ok := readID(input["taskId"])
	if !ok {
		return nil, false, &localBagSyncFailure{Code: 400, Message: "请指定直播任务和已保存的模板"}
	}
	selection := localBagSyncSelection{id: id, target: target}
	if target == "rest" && input["restCycle"] != nil {
		cycle, _ := readID(input["restCycle"])
		selection.restCycle = &cycle
	}
	return []localBagSyncSelection{selection}, false, nil
}
