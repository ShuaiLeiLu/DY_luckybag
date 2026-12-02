package main

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"strings"
)

type apiBodyPolicy uint8

const (
	apiBodyNone apiBodyPolicy = iota
	apiBodyJSON
	apiBodyRaw
)

type apiRoute struct {
	handler func(*server, http.ResponseWriter, *http.Request)
	public  bool
	body    apiBodyPolicy
}

var apiRoutes = map[string]apiRoute{
	"user/register":            {handler: (*server).register, public: true, body: apiBodyNone},
	"user/login":               {handler: (*server).login, public: true, body: apiBodyNone},
	"user/unbindByCredentials": {handler: (*server).unbindByCredentials, public: true, body: apiBodyNone},
	"history/importSQLite":     {handler: (*server).importSQLite, body: apiBodyRaw},
	"templates/import":         {handler: (*server).importTemplates, body: apiBodyRaw},
	"user/logout":              {handler: (*server).logout, body: apiBodyNone},
	"user/getUserInfo":         {handler: (*server).userInfo, body: apiBodyNone},
	"user/changePassword":      {handler: (*server).changePassword, body: apiBodyJSON},
	"user/activateInvite":      {handler: (*server).activateInvite, body: apiBodyJSON},
	"user/unbindRule":          {handler: (*server).unbindRule, body: apiBodyJSON},
	"user/unbindDevice":        {handler: (*server).unbindDevice, body: apiBodyJSON},
	"diagnostics/get":        {handler: (*server).diagnosticsGet, body: apiBodyJSON},
	"diagnostics/set":        {handler: (*server).diagnosticsSet, body: apiBodyJSON},
	"database/jsondb/get":    {handler: (*server).jsonGet, body: apiBodyJSON},
	"database/jsondb/set":    {handler: (*server).jsonSet, body: apiBodyJSON},
	"database/jsondb/delete": {handler: (*server).jsonDelete, body: apiBodyJSON},
	"notifications/sounds/get": {
		handler: func(s *server, w http.ResponseWriter, r *http.Request) { s.notificationSettingsGet(w, r, false) },
		body:    apiBodyJSON,
	},
	"notifications/sounds/set": {
		handler: func(s *server, w http.ResponseWriter, r *http.Request) { s.notificationSettingsSet(w, r, false) },
		body:    apiBodyJSON,
	},
	"notifications/settings/get": {
		handler: func(s *server, w http.ResponseWriter, r *http.Request) { s.notificationSettingsGet(w, r, true) },
		body:    apiBodyJSON,
	},
	"notifications/settings/set": {
		handler: func(s *server, w http.ResponseWriter, r *http.Request) { s.notificationSettingsSet(w, r, true) },
		body:    apiBodyJSON,
	},
	"notifications/feishu/test":            {handler: apiFunc(notificationFeishuTest), body: apiBodyJSON},
	"lottery/taskTemplateList":             {handler: (*server).templateList, body: apiBodyJSON},
	"lottery/taskTemplateSave":             {handler: (*server).templateSave, body: apiBodyJSON},
	"lottery/taskTemplateDelete":           {handler: (*server).templateDelete, body: apiBodyJSON},
	"lottery/taskTemplateDuplicate":        {handler: (*server).templateDuplicate, body: apiBodyJSON},
	"templates/previewBagPlan":             {handler: apiFunc(previewBagPlan), body: apiBodyJSON},
	"templates/inspectBagRound":            {handler: apiFunc(inspectBagRound), body: apiBodyJSON},
	"templates/archive":                    {handler: (*server).exportTemplates, body: apiBodyJSON},
	"history/import":                       {handler: (*server).importHistory, body: apiBodyJSON},
	"history/list":                         {handler: (*server).listHistory, body: apiBodyJSON},
	"reports/schedule/get":                 {handler: (*server).getDailySchedule, body: apiBodyJSON},
	"reports/schedule/save":                {handler: (*server).saveDailySchedule, body: apiBodyJSON},
	"reports/runs":                         {handler: (*server).listDailyReports, body: apiBodyJSON},
	"manager/startTask":                    {handler: (*server).startTask, body: apiBodyJSON},
	"manager/assignRoom":                   {handler: (*server).assignTaskRoom, body: apiBodyJSON},
	"manager/stopTask":                     {handler: (*server).stopTask, body: apiBodyJSON},
	"manager/testTaskStatus":               {handler: (*server).localBagTaskStatus, body: apiBodyJSON},
	"manager/liveLotteryStatus":            {handler: (*server).liveLotteryTaskStatus, body: apiBodyJSON},
	"manager/liveLotteryRunStatus":         {handler: (*server).liveLotteryRunStatus, body: apiBodyJSON},
	"manager/startLiveLotteryBatch":        {handler: (*server).startLiveLotteryBatch, body: apiBodyJSON},
	"manager/stopLiveLotteryBatch":         {handler: (*server).stopLiveLotteryBatch, body: apiBodyJSON},
	"manager/stopSelectedLiveLotteryTasks": {handler: (*server).stopSelectedLiveLotteryTasks, body: apiBodyJSON},
	"manager/stopLiveLotteryWindows":       {handler: (*server).stopLiveLotteryWindows, body: apiBodyJSON},
	"manager/liveLotteryUpdate":            {handler: (*server).updateLiveLotteryTask, body: apiBodyJSON},
	"manager/liveAccountObserved":          {handler: (*server).recordLiveAccountObservation, body: apiBodyJSON},
	"manager/syncTestTaskTemplate":         {handler: (*server).syncTestTaskTemplate, body: apiBodyJSON},
	"manager/syncLiveTemplate":             {handler: (*server).syncLiveTemplate, body: apiBodyJSON},
	"manager/listTestTaskSyncTargets":      {handler: (*server).listLocalBagSyncCandidates, body: apiBodyJSON},
	"manager/getGroupList":                 {handler: (*server).listBrowserGroups, body: apiBodyJSON},
	"manager/liveCollectionScope":          {handler: (*server).liveCollectionScope, body: apiBodyJSON},
	"browser/saveGroup":                    {handler: (*server).saveBrowserGroup, body: apiBodyJSON},
	"browser/removeGroup":                  {handler: (*server).removeBrowserGroup, body: apiBodyJSON},
	"browser/saveAccount":                  {handler: (*server).saveBrowserWindow, body: apiBodyJSON},
	"browser/bindTaskTemplate":             {handler: (*server).bindWindowTaskTemplate, body: apiBodyJSON},
	"browser/removeAccount":                {handler: (*server).removeBrowserWindow, body: apiBodyJSON},
	"browser/openAccountBrowser":           {handler: (*server).browserWindowProfile, body: apiBodyJSON},
	"browser/updateWallet":                 {handler: (*server).updateBrowserWallet, body: apiBodyJSON},
	"browser/syncCatalog":                  {handler: (*server).syncBrowserCatalog, body: apiBodyJSON},
	"browser/clearExceptionTags":           {handler: (*server).clearExceptionTags, body: apiBodyJSON},
	"v2/addLiveRoom":                       {handler: (*server).addCollectedBagRooms, body: apiBodyJSON},
	"v2/checkLiveRoom":                     {handler: (*server).checkCollectedBagRooms, body: apiBodyJSON},
	"v2/live-room/match":                   {handler: (*server).matchCollectedBagRooms, body: apiBodyJSON},
	"v2/live-room/online/targets":          {handler: (*server).onlineRefreshTargets, body: apiBodyJSON},
	"v2/live-room/online/report":           {handler: (*server).reportOnlineTotal, body: apiBodyJSON},
	"v2/client-config":                     {handler: (*server).clientConfig, body: apiBodyJSON},
	"taskSchedules/list":                   {handler: (*server).listTaskSchedules, body: apiBodyJSON},
	"taskSchedules/liveDispatch":           {handler: (*server).claimLiveScheduleTasks, body: apiBodyJSON},
	"taskSchedules/save":                   {handler: (*server).saveTaskSchedule, body: apiBodyJSON},
	"taskSchedules/setEnabled":             {handler: (*server).setTaskScheduleEnabled, body: apiBodyJSON},
	"taskSchedules/remove":                 {handler: (*server).removeTaskSchedule, body: apiBodyJSON},
	"taskSchedules/importLegacy":           {handler: (*server).importLegacyTaskSchedules, body: apiBodyJSON},
}

func apiFunc(handler func(http.ResponseWriter, *http.Request)) func(*server, http.ResponseWriter, *http.Request) {
	return func(_ *server, w http.ResponseWriter, r *http.Request) { handler(w, r) }
}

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
	route, registered := apiRoutes[path]
	if registered && route.public {
		route.handler(s, w, r)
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
	if registered && route.body == apiBodyRaw {
		route.handler(s, w, r)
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
	if !registered {
		write(w, response{Code: 404, Message: "本地服务未实现接口: " + path})
		return
	}
	route.handler(s, w, r)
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
