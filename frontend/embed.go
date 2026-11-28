package frontend

import "embed"

//go:embed web/index.html web/workspace.css web/workspace-template-config.js web/workspace.js
var Assets embed.FS
