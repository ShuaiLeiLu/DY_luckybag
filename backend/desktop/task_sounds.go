package main

import (
	"context"
	"encoding/json"
	"net/http"
	"strings"
	"time"
)

const winTaskSound = "playWinSound"
const errorTaskSound = "playErrorSound"

func (workspace *Workspace) notifyTaskSound(token, setting string) {
	ctx := context.Background()
	reply := workspace.requestWithToken(ctx, http.MethodPost, "/api/notifications/sounds/get",
		"application/json", strings.NewReader("{}"), 2*time.Second, token)
	var settings map[string]bool
	if reply.Code == 200 && json.Unmarshal(reply.Data, &settings) == nil && settings[setting] &&
		workspace.browserSessionCheck(ctx, token)() == nil {
		playTaskChime(setting)
	}
}
