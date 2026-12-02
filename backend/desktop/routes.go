package main

// workspaceRoutes is the canonical action-to-API-path table for the desktop
// bridge. frontend invoke(action) names and backend/api dispatch paths are
// checked against it by architecture_test.go.
var workspaceRoutes = map[string]string{
	"register":                "/api/user/register",
	"login":                   "/api/user/login",
	"unbindByCredentials":     "/api/user/unbindByCredentials",
	"userInfo":                "/api/user/getUserInfo",
	"changePassword":          "/api/user/changePassword",
	"activateInvite":          "/api/user/activateInvite",
	"unbindRule":              "/api/user/unbindRule",
	"unbindDevice":            "/api/user/unbindDevice",
	"listTemplates":           "/api/lottery/taskTemplateList",
	"saveTemplate":            "/api/lottery/taskTemplateSave",
	"duplicateTemplate":       "/api/lottery/taskTemplateDuplicate",
	"deleteTemplate":          "/api/lottery/taskTemplateDelete",
	"syncLiveTemplate":        "/api/manager/syncLiveTemplate",
	"listBrowserGroups":       "/api/manager/getGroupList",
	"bindWindowTaskTemplate":  "/api/browser/bindTaskTemplate",
	"clearExceptionTags":      "/api/browser/clearExceptionTags",
	"liveCollectionScope":     "/api/manager/liveCollectionScope",
	"listTaskSchedules":       "/api/taskSchedules/list",
	"saveTaskSchedule":        "/api/taskSchedules/save",
	"setTaskScheduleEnabled":  "/api/taskSchedules/setEnabled",
	"removeTaskSchedule":      "/api/taskSchedules/remove",
	"listHistory":             "/api/history/list",
	"getDiagnostics":          "/api/diagnostics/get",
	"saveDiagnostics":         "/api/diagnostics/set",
	"getNotificationSounds":   "/api/notifications/sounds/get",
	"saveNotificationSounds":  "/api/notifications/sounds/set",
	"getNotificationSettings": "/api/notifications/settings/get",
	"saveNotificationSettings": "/api/notifications/settings/set",
	"getValue":                "/api/database/jsondb/get",
	"setValue":                "/api/database/jsondb/set",
	"deleteValue":             "/api/database/jsondb/delete",
}
