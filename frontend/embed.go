package frontend

import "embed"

//go:embed web/index.html web/workspace-tokens.css web/workspace.css web/workspace-shell.css web/workspace-account-workspace.css web/workspace-backpack.css web/workspace-window-arrangement.css web/workspace-schedules.css web/workspace-template-config.js web/workspace-template-fields.js web/workspace.js web/workspace-account-workspace.js web/workspace-backpack.js web/workspace-collection.js web/workspace-settings.js web/workspace-ck.js web/workspace-window-arrangement.js web/workspace-browser-groups.js web/workspace-reports.js web/workspace-schedules.js
var Assets embed.FS
