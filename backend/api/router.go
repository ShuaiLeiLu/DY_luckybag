package main

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"strings"
)

func (s *server) api(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		w.Header().Set("Allow", "POST")
		write(w, response{Code: 405})
		return
	}
	if r.Header.Get("Origin") != "" || r.Header.Get("Sec-Fetch-Site") == "cross-site" {
		write(w, response{Code: 403, Message: "只接受本地客户端请求"})
		return
	}
	path := strings.TrimPrefix(r.URL.Path, "/api/")
	if path != "history/importSQLite" {
		r.Body = http.MaxBytesReader(w, r.Body, 1024*1024)
	}
	switch path {
	case "user/register":
		s.register(w, r)
		return
	case "user/login":
		s.login(w, r)
		return
	}
	identity, err := s.authenticate(r)
	if errors.Is(err, errSession) {
		write(w, response{Code: 401, Message: "请先登录本地账号"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	r = r.WithContext(context.WithValue(r.Context(), identityKey{}, identity))
	if path == "history/importSQLite" {
		s.importSQLite(w, r)
		return
	}
	if path == "templates/import" {
		s.importTemplates(w, r)
		return
	}
	if path != "user/logout" && path != "user/getUserInfo" {
		var values map[string]any
		if err := decode(r, &values); err != nil || values == nil {
			write(w, response{Code: 400, Message: "请求正文必须是 JSON 对象"})
			return
		}
		r = r.WithContext(context.WithValue(r.Context(), bodyKey{}, values))
	}
	switch path {
	case "user/logout":
		s.logout(w, r)
	case "user/getUserInfo":
		s.userInfo(w, r)
	case "diagnostics/get":
		s.diagnosticsGet(w, r)
	case "diagnostics/set":
		s.diagnosticsSet(w, r)
	case "database/jsondb/get":
		s.jsonGet(w, r)
	case "database/jsondb/set":
		s.jsonSet(w, r)
	case "database/jsondb/delete":
		s.jsonDelete(w, r)
	case "notifications/sounds/get":
		s.notificationSettingsGet(w, r, false)
	case "notifications/sounds/set":
		s.notificationSettingsSet(w, r, false)
	case "notifications/settings/get":
		s.notificationSettingsGet(w, r, true)
	case "notifications/settings/set":
		s.notificationSettingsSet(w, r, true)
	case "notifications/feishu/test":
		notificationFeishuTest(w, r)
	case "lottery/taskTemplateList":
		s.templateList(w, r)
	case "lottery/taskTemplateSave":
		s.templateSave(w, r)
	case "lottery/taskTemplateDelete":
		s.templateDelete(w, r)
	case "lottery/taskTemplateDuplicate":
		s.templateDuplicate(w, r)
	case "templates/previewBagPlan":
		previewBagPlan(w, r)
	case "templates/inspectBagRound":
		inspectBagRound(w, r)
	case "templates/archive":
		s.exportTemplates(w, r)
	case "history/import":
		s.importHistory(w, r)
	case "history/list":
		s.listHistory(w, r)
	case "reports/schedule/get":
		s.getDailySchedule(w, r)
	case "reports/schedule/save":
		s.saveDailySchedule(w, r)
	case "reports/runs":
		s.listDailyReports(w, r)
	case "manager/startTask":
		s.startTask(w, r)
	case "manager/assignRoom":
		s.assignTaskRoom(w, r)
	case "manager/stopTask":
		s.stopTask(w, r)
	case "manager/testTaskStatus":
		s.localBagTaskStatus(w, r)
	case "manager/liveLotteryStatus":
		s.liveLotteryTaskStatus(w, r)
	case "manager/liveLotteryRunStatus":
		s.liveLotteryRunStatus(w, r)
	case "manager/startLiveLotteryBatch":
		s.startLiveLotteryBatch(w, r)
	case "manager/stopLiveLotteryBatch":
		s.stopLiveLotteryBatch(w, r)
	case "manager/stopSelectedLiveLotteryTasks":
		s.stopSelectedLiveLotteryTasks(w, r)
	case "manager/stopLiveLotteryWindows":
		s.stopLiveLotteryWindows(w, r)
	case "manager/liveLotteryUpdate":
		s.updateLiveLotteryTask(w, r)
	case "manager/liveAccountObserved":
		s.recordLiveAccountObservation(w, r)
	case "manager/syncTestTaskTemplate":
		s.syncTestTaskTemplate(w, r)
	case "manager/syncLiveTemplate":
		s.syncLiveTemplate(w, r)
	case "manager/listTestTaskSyncTargets":
		s.listLocalBagSyncCandidates(w, r)
	case "manager/getGroupList":
		s.listBrowserGroups(w, r)
	case "manager/liveCollectionScope":
		s.liveCollectionScope(w, r)
	case "browser/saveGroup":
		s.saveBrowserGroup(w, r)
	case "browser/removeGroup":
		s.removeBrowserGroup(w, r)
	case "browser/saveAccount":
		s.saveBrowserWindow(w, r)
	case "browser/bindTaskTemplate":
		s.bindWindowTaskTemplate(w, r)
	case "browser/removeAccount":
		s.removeBrowserWindow(w, r)
	case "browser/openAccountBrowser":
		s.browserWindowProfile(w, r)
	case "v2/addLiveRoom":
		s.addCollectedBagRooms(w, r)
	case "v2/checkLiveRoom":
		s.checkCollectedBagRooms(w, r)
	case "v2/live-room/match":
		s.matchCollectedBagRooms(w, r)
	case "taskSchedules/list":
		s.listTaskSchedules(w, r)
	case "taskSchedules/liveDispatch":
		s.claimLiveScheduleTasks(w, r)
	case "taskSchedules/save":
		s.saveTaskSchedule(w, r)
	case "taskSchedules/setEnabled":
		s.setTaskScheduleEnabled(w, r)
	case "taskSchedules/remove":
		s.removeTaskSchedule(w, r)
	case "taskSchedules/importLegacy":
		s.importLegacyTaskSchedules(w, r)
	default:
		write(w, response{Code: 404, Message: "本地服务未实现接口: " + path})
	}
}

func decode(r *http.Request, dst any) error {
	decoder := json.NewDecoder(r.Body)
	decoder.UseNumber()
	if err := decoder.Decode(dst); err != nil {
		return err
	}
	if decoder.Decode(new(any)) != io.EOF {
		return errors.New("multiple or malformed JSON values")
	}
	return nil
}

type bodyKey struct{}

func body(r *http.Request) map[string]any { return r.Context().Value(bodyKey{}).(map[string]any) }
func who(r *http.Request) string          { return currentUser(r).UserName }
