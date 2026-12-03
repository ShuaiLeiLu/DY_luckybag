pub(crate) const SYNC_LIVE_TEMPLATE: &str = "/api/manager/syncLiveTemplate";

pub(crate) fn lookup(action: &str) -> Option<&'static str> {
    Some(match action {
        "register" => "/api/user/register",
        "login" => "/api/user/login",
        "unbindByCredentials" => "/api/user/unbindByCredentials",
        "userInfo" => "/api/user/getUserInfo",
        "changePassword" => "/api/user/changePassword",
        "activateInvite" => "/api/user/activateInvite",
        "unbindRule" => "/api/user/unbindRule",
        "unbindDevice" => "/api/user/unbindDevice",
        "listTemplates" => "/api/lottery/taskTemplateList",
        "saveTemplate" => "/api/lottery/taskTemplateSave",
        "duplicateTemplate" => "/api/lottery/taskTemplateDuplicate",
        "deleteTemplate" => "/api/lottery/taskTemplateDelete",
        "syncLiveTemplate" => SYNC_LIVE_TEMPLATE,
        "listBrowserGroups" => "/api/manager/getGroupList",
        "bindWindowTaskTemplate" => "/api/browser/bindTaskTemplate",
        "liveCollectionScope" => "/api/manager/liveCollectionScope",
        "listTaskSchedules" => "/api/taskSchedules/list",
        "saveTaskSchedule" => "/api/taskSchedules/save",
        "setTaskScheduleEnabled" => "/api/taskSchedules/setEnabled",
        "removeTaskSchedule" => "/api/taskSchedules/remove",
        "listHistory" => "/api/history/list",
        "getDiagnostics" => "/api/diagnostics/get",
        "saveDiagnostics" => "/api/diagnostics/set",
        "getNotificationSettings" => "/api/notifications/settings/get",
        "saveNotificationSettings" => "/api/notifications/settings/set",
        "getValue" => "/api/database/jsondb/get",
        "setValue" => "/api/database/jsondb/set",
        _ => return None,
    })
}
