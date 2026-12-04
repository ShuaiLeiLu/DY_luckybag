package frontend

import "embed"

//go:embed web/index.html web/*.css web/*.js web/*.mp3
var Assets embed.FS
