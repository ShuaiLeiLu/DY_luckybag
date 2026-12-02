package main

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math"
	"net/http"
	"slices"
	"strconv"
	"time"

	"github.com/jackc/pgx/v5"
)

type assignedTaskRoom struct {
	collectedMatchResult
	AssignmentKey             string               `json:"assignmentKey,omitempty"`
	LotteryScope              string               `json:"lotteryScope,omitempty"`
	Retryable                 *bool                `json:"retryable,omitempty"`
	RoomLoadTimeoutSeconds    int64                `json:"roomLoadTimeoutSeconds,omitempty"`
	LotteryFindTimeoutSeconds int64                `json:"lotteryFindTimeoutSeconds,omitempty"`
	RedBagFindTimeoutSeconds  int64                `json:"redBagFindTimeoutSeconds,omitempty"`
	AutoPauseLive             bool                 `json:"autoPauseLive"`
	CloseBrowserAfterBagOpen  bool                 `json:"closeBrowserAfterBagOpen,omitempty"`
	CloseBrowserWhenNoMatch   bool                 `json:"closeBrowserWhenNoMatch,omitempty"`
	DisableBalanceCheck       bool                 `json:"disableBalanceCheck,omitempty"`
	BeforeJoinWait            *activityTimingRange `json:"beforeJoinWait,omitempty"`
	PreciseSecondJoin         *activityTimingRange `json:"preciseSecondJoin,omitempty"`
	SecondInspectMinimum      *float64             `json:"secondInspectMinimum,omitempty"`
	RedBagPanelMaxRemaining   *float64             `json:"redBagPanelMaxRemaining,omitempty"`
}

type liveRoomAssignment struct {
	Key        string `json:"key"`
	ActivityID string `json:"activityId"`
	WebRID     string `json:"webRid"`
	RoomID     string `json:"roomId"`
	EndTime    int64  `json:"endTime"`
	Accepted   bool   `json:"accepted,omitempty"`
	Settled    bool   `json:"settled,omitempty"`
}

type activityTimingRange struct {
	Minimum int64 `json:"minimum"`
	Maximum int64 `json:"maximum"`
}

func readActivityTimingRange(config map[string]any, key, minimum, maximum string) *activityTimingRange {
	field, _ := config[key].(map[string]any)
	if !bagJSONTruthy(field["enabled"]) {
		return nil
	}
	minField, _ := config[minimum].(map[string]any)
	maxField, _ := config[maximum].(map[string]any)
	first, minOK := collectedNonnegativeCount(minField["value"])
	last, maxOK := collectedNonnegativeCount(maxField["value"])
	const maxDurationSeconds = int64((1<<63 - 1) / time.Second)
	if !minOK || !maxOK || first > maxDurationSeconds || last > maxDurationSeconds {
		return &activityTimingRange{Minimum: -1, Maximum: -1}
	}
	return &activityTimingRange{Minimum: first, Maximum: last}
}

func readSecondInspectMinimum(config map[string]any, activityType *float64) *float64 {
	settings, _ := config["secondInspect"].(map[string]any)
	if !bagJSONTruthy(settings["enabled"]) {
		return nil
	}
	kind := "free"
	if activityType != nil && *activityType == fansClubLotteryType {
		kind = "paid"
	}
	minimum, valid := optionalBagRangeNumber(settings[kind])
	if !valid || minimum <= 0 {
		minimum, valid = optionalBagRangeNumber(settings["value"])
	}
	if !valid || minimum < 0 {
		minimum = 0
	}
	return &minimum
}

func templateMatchCriteria(config map[string]any, lotteryScope string) (collectedMatchCriteria, bool) {
	kind := taskTypeValue(config)
	filters := map[string]any{"maxAccountsPerRoom": templateRoomAccountLimit(config)}
	setNumber := func(key string, value float64) {
		filters[key] = json.Number(strconv.FormatFloat(value, 'g', -1, 64))
	}
	switch kind {
	case "lottery":
		if lotteryScope == "" {
			round := evaluateBagRound(resolveBagPlan(config), bagRoundState{}, 0, 0)
			if round.Round.Slot == nil {
				return collectedMatchCriteria{}, false
			}
			lotteryScope = "freeOnly"
			if *round.Round.Slot == "paid" {
				lotteryScope = "fansClubOnly"
			}
		}
		switch lotteryScope {
		case "fansClubOnly":
			filters["fansClubOnly"] = true
		case "freeOnly":
			filters["allowFansClub"] = false
		}
		if setting, _ := config["smallRemainTimeSeconds"].(map[string]any); bagJSONTruthy(setting["enabled"]) {
			for _, bound := range [][2]string{{"minRemainSeconds", "smallRemainMinTimeSeconds"}, {"maxRemainSeconds", "smallRemainMaxTimeSeconds"}} {
				field, _ := config[bound[1]].(map[string]any)
				setNumber(bound[0], lotteryMatchNumber(field))
			}
		}
		switch legacyChoice(config["lotteryRange"]) {
		case "small":
			setNumber("maxAverageDiamond", 10)
		case "large":
			setNumber("minAverageDiamond", 11)
		case "custom":
			if value, ok := optionalBagRangeNumber(legacySetting(config, "minAverageDiamond")["value"]); ok {
				setNumber("minAverageDiamond", value)
			}
			if value, ok := optionalBagRangeNumber(legacySetting(config, "maxAverageDiamond")["value"]); ok {
				setNumber("maxAverageDiamond", value)
			}
		}
		if field, _ := config["smallMiniMumPackageSize"].(map[string]any); bagJSONTruthy(field["enabled"]) {
			setNumber("minLuckyCount", minimumPackageSizeNumber(field, lotteryScope == "fansClubOnly"))
		}
		for _, bound := range [][2]string{{"maxOnlineTotal", "smallLimitOnlineTotal"}, {"minHitRate", "hitRate"}} {
			field, _ := config[bound[1]].(map[string]any)
			if bagJSONTruthy(field["enabled"]) {
				setNumber(bound[0], lotteryMatchNumber(field))
			}
		}
	case "redBag":
		var subtypes []any
		selection := redBagTemplateSubtypes(config)
		redBagType := collectedRedBagSubtypeType(selection[0])
		for _, subtype := range selection {
			subtypes = append(subtypes, subtype)
			if collectedRedBagSubtypeType(subtype) != redBagType {
				redBagType = 0
			}
		}
		filters["redBagSubTypes"] = subtypes
		if redBagType != 0 {
			filters["redBagType"] = redBagType
		}
		minimum, maximum := redBagTemplateRemaining(config)
		setNumber("minRemainSeconds", minimum)
		setNumber("maxRemainSeconds", maximum)
		if field, _ := config["redBagCopiesCount"].(map[string]any); bagJSONTruthy(field["enabled"]) {
			if value := lotteryMatchNumber(field); !math.IsNaN(value) {
				setNumber("minCopiesCount", value)
			}
		}
		for _, rangeField := range [][3]string{{"redBagTotalDiamonds", "minPrizeCount", "maxPrizeCount"}, {"redBagSingleAverageFilter", "minAverageDiamond", "maxAverageDiamond"}} {
			field, _ := config[rangeField[0]].(map[string]any)
			if bagJSONTruthy(field["enabled"]) {
				if value, ok := optionalBagRangeNumber(field["value"]); ok {
					setNumber(rangeField[1], value)
				}
				if value, ok := optionalBagRangeNumber(field["max"]); ok {
					setNumber(rangeField[2], value)
				}
			}
		}
	default:
		return collectedMatchCriteria{}, false
	}
	switch bagChoiceValue(config["joinCountMode"]) {
	case "smart":
		filters["smartSelectJoinCount"] = true
	case "fixed":
		filters["smartSelectJoinCount"] = false
	default:
		filters["smartSelectJoinCount"] = bagJSONTruthy(legacySetting(config, "smartSelectJoinCount")["enabled"])
	}
	mode := "totalValue"
	switch value := legacySetting(config, "selectLiveRoom")["value"].(type) {
	case json.Number, float64:
		if bagJSONNumber(value) == 2 {
			mode = "random"
		}
	}
	return collectedMatchFilters(map[string]any{
		"taskType":        kind,
		"filters":         filters,
		"allowAdjustment": bagJSONTruthy(legacySetting(config, "allowAdjustment")["enabled"]),
		"order": map[string]any{
			"mode":           mode,
			"preferThousand": bagJSONTruthy(legacySetting(config, "priorityOneThousand")["enabled"]),
		},
	})
}

func templateRoomAccountLimit(config map[string]any) int64 {
	raw := config["maxAccountsPerRoom"]
	if field, wrapped := raw.(map[string]any); wrapped {
		raw = field["value"]
	}
	limit := bagJSONNumber(raw)
	if math.IsNaN(limit) || math.IsInf(limit, 0) {
		return 1
	}
	return int64(max(1, min(20, math.Round(limit))))
}

func matchTaskRoom(criteria collectedMatchCriteria, rooms []collectedMatchRoom, skippedIDs []string, now int64) collectedMatchResult {
	if len(skippedIDs) > 0 {
		skipped := make(map[string]bool, len(skippedIDs))
		for _, id := range skippedIDs {
			skipped[id] = true
		}
		rooms = slices.DeleteFunc(rooms, func(room collectedMatchRoom) bool {
			return room.kind == criteria.kind && (skipped[room.LotteryID] || skipped[room.RedBagID])
		})
	}
	return criteria.matchResult(rooms, now)
}

func (s *server) assignTaskRoom(w http.ResponseWriter, r *http.Request) {
	values := body(r)
	windowID, windowOK := readID(values["windowId"])
	templateID, templateOK := readID(values["templateId"])
	if !windowOK || !templateOK {
		write(w, response{Code: 400, Message: "请选择账号窗口和任务模板"})
		return
	}
	skippedIDs, validSkippedIDs := readCollectedRoomIDs(values["skippedActivityIds"])
	if !validSkippedIDs {
		write(w, response{Code: 400, Message: "跳过的活动编号无效"})
		return
	}
	owner := currentUser(r).UserID
	var owned bool
	if err := s.db.QueryRow(r.Context(), "select exists(select 1 from browser_windows where user_id=$1 and id=$2)", owner, windowID).Scan(&owned); err != nil {
		serverError(w, err)
		return
	}
	if !owned {
		write(w, response{Code: 404, Message: "账号窗口不存在"})
		return
	}
	var payload json.RawMessage
	var task liveLotteryTask
	var tx pgx.Tx
	var db interface {
		liveLotteryQueryer
		templateReferenceReader
	} = s.db
	ctx := r.Context()
	result := collectedMatchResult{RequestID: strconv.FormatInt(windowID, 10), Status: "ERROR"}
	liveTask := values["liveTaskId"] != nil
	if liveTask {
		taskID, ok := readID(values["liveTaskId"])
		if !ok {
			write(w, response{Code: 400, Message: "直播任务编号无效"})
			return
		}
		var err error
		if values["trackAssignment"] == true {
			// Serialize match selection with template updates for this task.
			tx, err = s.db.Begin(ctx)
			if err != nil {
				serverError(w, err)
				return
			}
			defer tx.Rollback(ctx)
			db = tx
			task, err = lockLiveLotteryTask(ctx, tx, owner, taskID)
			if err == nil && (task.WindowID != windowID || task.Status != "waiting" || task.configSnapshot == nil || task.scheduleEnded(time.Now())) {
				err = pgx.ErrNoRows
			}
			if err == nil {
				payload = task.configSnapshot
			}
		} else {
			err = db.QueryRow(ctx, `select config,progress,rest_template,active_rest_template,task_type,template_id from live_lottery_tasks
			where id=$1 and user_id=$2 and window_id=$3 and status='waiting' and config is not null
			and (schedule_deadline is null or schedule_deadline>now())`,
				taskID, owner, windowID).Scan(&payload, &task.Progress, &task.restTemplate, &task.activeRest, &task.TaskType, &task.TemplateID)
		}
		if errors.Is(err, pgx.ErrNoRows) {
			write(w, response{Code: 409, Message: "直播任务已停止或状态已变化"})
			return
		}
		if err != nil {
			serverError(w, err)
			return
		}
		if task.Progress.waitingAfterDraw(time.Now()) {
			result.Status = "NO_MATCH"
			write(w, response{Code: 200, Data: result})
			return
		}
		if task.matchAssignment != nil && task.matchAssignment.Accepted && task.matchAssignment.EndTime > time.Now().Unix() {
			result.Status = "NO_MATCH"
			write(w, response{Code: 200, Data: result})
			return
		}
		if task.TemplateID != templateID || !task.matchesPhase(values) || !task.matchesTemplateRevision(values) || (task.Progress != nil && task.Progress.ResumeAt != nil &&
			(!task.isFilling() || task.Progress.Fill.BlockedAt != nil || !time.Now().Before(*task.Progress.ResumeAt))) {
			result.Status = "NO_MATCH"
			write(w, response{Code: 200, Data: result})
			return
		}
	} else {
		template, err := scanTemplate(s.db.QueryRow(r.Context(), "select "+templateColumns+" from task_templates where id=$1 and username=$2", templateID, who(r)), false)
		if errors.Is(err, pgx.ErrNoRows) {
			write(w, response{Code: 404, Message: "任务模板不存在"})
			return
		}
		if err != nil {
			serverError(w, err)
			return
		}
		payload = template.Payload
	}
	config, err := decodeLocalBagConfig(payload)
	if err != nil {
		write(w, response{Code: 400, Message: "任务模板数据无效"})
		return
	}
	config, err = task.effectiveConfig(config)
	if err != nil {
		write(w, response{Code: 400, Message: "临时模板数据无效"})
		return
	}
	scope := task.lotteryRequestScope(config)
	if scope == "all" && values["fansClubLottery"] != true {
		scope = "freeOnly"
	}
	criteria, ok := templateMatchCriteria(config, scope)
	switch {
	case !ok:
		result.Status, result.Message = "ERROR", "本机暂不能判定该模板的首轮筛选条件"
	case liveTask && criteria.fansClubRequired != nil && *criteria.fansClubRequired && values["fansClubLottery"] != true:
		result.Status, result.Message = "ERROR", "粉丝团福袋自动参与需要新版桌面程序"
	}
	if result.Message != "" {
		retryable := false
		write(w, response{Code: 200, Data: assignedTaskRoom{collectedMatchResult: result, Retryable: &retryable}})
		return
	}
	now := time.Now().Unix()
	rooms, err := readCollectedMatchRooms(ctx, db, owner, now)
	if err != nil {
		serverError(w, err)
		return
	}
	if liveTask {
		canVerifySpend := values["redBagSpend"] == true
		rooms = slices.DeleteFunc(rooms, func(room collectedMatchRoom) bool {
			if room.kind != criteria.kind {
				return false
			}
			return room.RoomID == nil || (room.kind == "redBag" && (room.Type == nil || (!canVerifySpend && redBagGiftRequired(room.SubType))))
		})
		rooms, err = availableLiveLotteryRooms(ctx, db, owner, windowID, now, criteria.roomLimit, rooms)
		if err != nil {
			serverError(w, err)
			return
		}
	}
	matched := matchTaskRoom(criteria, rooms, skippedIDs, now)
	matched.RequestID = result.RequestID
	result = matched
	assignment := assignedTaskRoom{collectedMatchResult: result}
	if liveTask && result.Status == "NO_MATCH" {
		err := db.QueryRow(ctx, `select value->'closeBrowserWhenNoMatch' is not distinct from 'true'::jsonb
			from diagnostics where username=$1`, who(r)).Scan(&assignment.CloseBrowserWhenNoMatch)
		if err != nil && !errors.Is(err, pgx.ErrNoRows) {
			serverError(w, err)
			return
		}
	}
	if tx != nil && result.Status == "NO_MATCH" && task.Progress != nil {
		message := result.Message
		if task.Progress.MatchMessage != message {
			if _, err := tx.Exec(ctx, `update live_lottery_tasks set progress=jsonb_set(progress,'{matchMessage}',to_jsonb($2::text)) where id=$1`, task.ID, message); err != nil {
				serverError(w, err)
				return
			}
			if err := tx.Commit(ctx); err != nil {
				serverError(w, err)
				return
			}
		}
	}
	if result.Room != nil {
		room := result.Room
		assignment.BeforeJoinWait = readActivityTimingRange(config, "beforeJoinWait", "beforeJoinWaitMinSeconds", "beforeJoinWaitMaxSeconds")
		if criteria.kind == "lottery" {
			assignment.LotteryScope = "all"
			if criteria.fansClubRequired != nil {
				assignment.LotteryScope = "freeOnly"
				if *criteria.fansClubRequired {
					assignment.LotteryScope = "fansClubOnly"
				}
			}
			assignment.PreciseSecondJoin = readActivityTimingRange(config, "preciseSecondJoin", "preciseMinSecondJoin", "preciseMaxSecondJoin")
			assignment.SecondInspectMinimum = readSecondInspectMinimum(config, result.Room.Type)
		} else if criteria.kind == "redBag" {
			field, _ := config["redBagGrabFirst"].(map[string]any)
			if raw, configured := field["value"]; configured && bagJSONTruthy(field["enabled"]) {
				maximum := bagJSONNumber(raw)
				if math.IsInf(maximum, -1) {
					maximum = -math.MaxFloat64
				}
				if !math.IsNaN(maximum) && !math.IsInf(maximum, 0) {
					assignment.RedBagPanelMaxRemaining = &maximum
				}
			}
		}
		timeoutKey := "lotteryRoomLoadTimeoutSeconds"
		findKey := "lotteryFindTimeoutSeconds"
		balanceKey := "insufficientBalanceAction"
		if criteria.kind == "redBag" {
			timeoutKey = "redBagRoomLoadTimeoutSeconds"
			findKey = "redBagFindTimeoutSeconds"
			balanceKey = "redBagInsufficientBalanceAction"
		}
		var timeout, find, paused, closeAfterDraw json.RawMessage
		var balanceAction string
		if err := db.QueryRow(ctx, `select value->($2::text),value->($3::text),value->'autoPauseLive',value->'closeBrowserAfterBagOpen',coalesce(value->>($4::text),'')
			from diagnostics where username=$1`, who(r), timeoutKey, findKey, balanceKey).Scan(&timeout, &find, &paused, &closeAfterDraw, &balanceAction); err != nil && !errors.Is(err, pgx.ErrNoRows) {
			serverError(w, err)
			return
		}
		assignment.DisableBalanceCheck = balanceAction == "off"
		var loadSeconds, findSeconds int64
		if json.Unmarshal(timeout, &loadSeconds) == nil && loadSeconds > 0 {
			assignment.RoomLoadTimeoutSeconds = loadSeconds
		}
		if json.Unmarshal(find, &findSeconds) == nil && findSeconds > 0 {
			if criteria.kind == "redBag" {
				assignment.RedBagFindTimeoutSeconds = findSeconds
			} else {
				assignment.LotteryFindTimeoutSeconds = findSeconds
			}
		}
		assignment.AutoPauseLive = true
		_ = json.Unmarshal(paused, &assignment.AutoPauseLive)
		_ = json.Unmarshal(closeAfterDraw, &assignment.CloseBrowserAfterBagOpen)
		if tx != nil {
			activityID := room.LotteryID
			if room.kind == "redBag" {
				activityID = room.RedBagID
			}
			var key [16]byte
			if _, err := rand.Read(key[:]); err != nil {
				serverError(w, err)
				return
			}
			match := liveRoomAssignment{Key: hex.EncodeToString(key[:]), ActivityID: activityID, WebRID: room.WebRID, RoomID: *room.RoomID, EndTime: room.EndTime}
			if _, err := tx.Exec(ctx, "update live_lottery_tasks set match_assignment=$2 where id=$1", task.ID, match); err != nil {
				serverError(w, err)
				return
			}
			if err := tx.Commit(ctx); err != nil {
				serverError(w, err)
				return
			}
			assignment.AssignmentKey = match.Key
		}
	}
	write(w, response{Code: 200, Data: assignment})
}
