package main

// workspaceRoutes is the canonical action-to-API-path table for the desktop
// bridge. frontend invoke(action) names and backend/api dispatch paths are
// checked against it by architecture_test.go.
var workspaceRoutes = map[string]string{
	"health": "/health", "register": "/api/user/register", "login": "/api/user/login", "logout": "/api/user/logout",
	"changePassword": "/api/user/changePassword",
	"listTemplates":  "/api/lottery/taskTemplateList", "saveTemplate": "/api/lottery/taskTemplateSave",
	"duplicateTemplate": "/api/lottery/taskTemplateDuplicate", "deleteTemplate": "/api/lottery/taskTemplateDelete",
	"previewBagPlan": "/api/templates/previewBagPlan", "inspectBagRound": "/api/templates/inspectBagRound",
	"startTestBagTask": "/api/manager/startTask", "stopTestBagTask": "/api/manager/stopTask", "getTestBagTask": "/api/manager/testTaskStatus",
	"syncTestTaskTemplate":    "/api/manager/syncTestTaskTemplate",
	"syncLiveTemplate":        "/api/manager/syncLiveTemplate",
	"listTestTaskSyncTargets": "/api/manager/listTestTaskSyncTargets",
	"listBrowserGroups":       "/api/manager/getGroupList", "saveBrowserGroup": "/api/browser/saveGroup",
	"removeBrowserGroup": "/api/browser/removeGroup", "saveBrowserWindow": "/api/browser/saveAccount",
	"bindWindowTaskTemplate": "/api/browser/bindTaskTemplate",
	"removeBrowserWindow":    "/api/browser/removeAccount",
	"clearExceptionTags":     "/api/browser/clearExceptionTags",
	"matchAccountRoom":       "/api/manager/assignRoom",
	"listTaskSchedules":      "/api/taskSchedules/list", "saveTaskSchedule": "/api/taskSchedules/save",
	"setTaskScheduleEnabled": "/api/taskSchedules/setEnabled", "removeTaskSchedule": "/api/taskSchedules/remove",
	"importHistory": "/api/history/import", "listHistory": "/api/history/list",
	"getDailySchedule": "/api/reports/schedule/get", "saveDailySchedule": "/api/reports/schedule/save", "listDailyReports": "/api/reports/runs",
	"getDiagnostics": "/api/diagnostics/get", "saveDiagnostics": "/api/diagnostics/set",
	"getNotificationSounds": "/api/notifications/sounds/get", "saveNotificationSounds": "/api/notifications/sounds/set",
	"getNotificationSettings": "/api/notifications/settings/get", "saveNotificationSettings": "/api/notifications/settings/set",
	"testFeishuNotification": "/api/notifications/feishu/test",
	"getValue":               "/api/database/jsondb/get", "setValue": "/api/database/jsondb/set", "deleteValue": "/api/database/jsondb/delete",
}
