package frontend

import "embed"

//go:embed web/index.html web/workspace-tokens.css web/workspace.css web/workspace-template-config.js web/workspace.js web/workspace-collection.js web/workspace-settings.js web/workspace-browser-groups.js web/workspace-reports.js web/workspace-schedules.js
var Assets embed.FS
