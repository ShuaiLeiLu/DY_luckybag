package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/jackc/pgx/v5"
)

type syncBrowserCatalogWindow struct {
	ExternalID string `json:"externalId"`
	Seq        int    `json:"seq"`
	Name       string `json:"name"`
}

type syncBrowserCatalogGroup struct {
	ExternalID string                     `json:"externalId"`
	Name       string                     `json:"name"`
	Windows    []syncBrowserCatalogWindow `json:"windows"`
}

type syncBrowserCatalogRequest struct {
	Groups []syncBrowserCatalogGroup `json:"groups"`
}

func sanitizeSyncedBrowserName(raw, fallback string) string {
	cleaned := strings.Map(func(r rune) rune {
		if unicode.IsControl(r) {
			return -1
		}
		return r
	}, strings.TrimSpace(raw))
	if cleaned == "" {
		cleaned = fallback
	}
	if utf8.RuneCountInString(cleaned) > 72 {
		runes := []rune(cleaned)
		cleaned = string(runes[:72])
	}
	return cleaned
}

func uniqueSyncedName(base string, seq int, extID string, used map[string]bool) string {
	candidate := base
	if !used[candidate] {
		used[candidate] = true
		return candidate
	}
	if seq > 0 {
		candidate = fmt.Sprintf("%s #%d", base, seq)
		if !used[candidate] {
			used[candidate] = true
			return candidate
		}
	}
	short := extID
	if len(short) > 6 {
		short = short[:6]
	}
	candidate = fmt.Sprintf("%s (%s)", base, short)
	for suffix := 2; used[candidate]; suffix++ {
		candidate = fmt.Sprintf("%s (%s-%d)", base, short, suffix)
	}
	used[candidate] = true
	return candidate
}

func (s *server) syncBrowserCatalog(w http.ResponseWriter, r *http.Request) {
	raw, err := json.Marshal(body(r))
	if err != nil {
		write(w, response{Code: 400, Message: "无效的浏览器目录同步请求"})
		return
	}
	var payload syncBrowserCatalogRequest
	if json.Unmarshal(raw, &payload) != nil {
		write(w, response{Code: 400, Message: "无效的浏览器目录同步请求"})
		return
	}
	ctx := r.Context()
	owner := currentUser(r).UserID
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)

	seenGroupExt := make(map[string]bool, len(payload.Groups))
	seenWindowExt := make(map[string]bool)
	usedGroupNames := make(map[string]bool, len(payload.Groups))
	groupExtIDs := make([]string, 0, len(payload.Groups))
	windowExtIDs := make([]string, 0)

	// Avoid temporary unique(user_id,name) / unique(user_id,group_id,name) collisions
	// when BitBrowser groups or windows are renamed or swapped.
	if _, err := tx.Exec(ctx, `update browser_windows set name='__sync_tmp_'||id::text where user_id=$1 and external_id is not null and external_id<>''`, owner); err != nil {
		serverError(w, err)
		return
	}
	if _, err := tx.Exec(ctx, `update browser_groups set name='__sync_tmp_'||id::text where user_id=$1 and external_id is not null and external_id<>''`, owner); err != nil {
		serverError(w, err)
		return
	}

	// Reserve names of non-external local groups so synced groups never collide with them.
	localRows, err := tx.Query(ctx, `select name from browser_groups where user_id=$1 and (external_id is null or external_id='')`, owner)
	if err != nil {
		serverError(w, err)
		return
	}
	for localRows.Next() {
		var name string
		if err := localRows.Scan(&name); err == nil {
			usedGroupNames[name] = true
		}
	}
	localRows.Close()

	for groupIdx, group := range payload.Groups {
		extGroupID := strings.TrimSpace(group.ExternalID)
		if extGroupID == "" || seenGroupExt[extGroupID] {
			continue
		}
		seenGroupExt[extGroupID] = true
		groupExtIDs = append(groupExtIDs, extGroupID)
		baseGroupName := sanitizeSyncedBrowserName(group.Name, fmt.Sprintf("分组 %d", groupIdx+1))
		groupName := uniqueSyncedName(baseGroupName, groupIdx+1, extGroupID, usedGroupNames)

		var groupID int64
		err := tx.QueryRow(ctx, `select id from browser_groups where user_id=$1 and external_id=$2`, owner, extGroupID).Scan(&groupID)
		if errors.Is(err, pgx.ErrNoRows) {
			err = tx.QueryRow(ctx, `insert into browser_groups(user_id,name,external_id) values($1,$2,$3) returning id`, owner, groupName, extGroupID).Scan(&groupID)
		} else if err == nil {
			_, err = tx.Exec(ctx, `update browser_groups set name=$3 where user_id=$1 and id=$2`, owner, groupID, groupName)
		}
		if err != nil {
			serverError(w, err)
			return
		}

		usedWindowNames := make(map[string]bool, len(group.Windows))
		localWinRows, err := tx.Query(ctx, `select name from browser_windows where user_id=$1 and group_id=$2 and (external_id is null or external_id='')`, owner, groupID)
		if err != nil {
			serverError(w, err)
			return
		}
		for localWinRows.Next() {
			var name string
			if err := localWinRows.Scan(&name); err == nil {
				usedWindowNames[name] = true
			}
		}
		localWinRows.Close()

		for winIdx, win := range group.Windows {
			extWinID := strings.TrimSpace(win.ExternalID)
			if extWinID == "" || seenWindowExt[extWinID] {
				continue
			}
			seenWindowExt[extWinID] = true
			windowExtIDs = append(windowExtIDs, extWinID)
			seq := win.Seq
			if seq < 0 {
				seq = 0
			}
			fallback := fmt.Sprintf("窗口 %d", winIdx+1)
			if seq > 0 {
				fallback = fmt.Sprintf("窗口 %d", seq)
			}
			winName := uniqueSyncedName(sanitizeSyncedBrowserName(win.Name, fallback), seq, extWinID, usedWindowNames)

			var winID int64
			err := tx.QueryRow(ctx, `select id from browser_windows where user_id=$1 and external_id=$2`, owner, extWinID).Scan(&winID)
			if errors.Is(err, pgx.ErrNoRows) {
				err = tx.QueryRow(ctx, `insert into browser_windows(user_id,group_id,name,external_id,seq) values($1,$2,$3,$4,$5) returning id`,
					owner, groupID, winName, extWinID, seq).Scan(&winID)
			} else if err == nil {
				_, err = tx.Exec(ctx, `update browser_windows set group_id=$3,name=$4,seq=$5 where user_id=$1 and id=$2`,
					owner, winID, groupID, winName, seq)
			}
			if err != nil {
				serverError(w, err)
				return
			}
		}
	}

	// Remove stale previously-synced external windows/groups that no longer exist in BitBrowser.
	if len(windowExtIDs) == 0 {
		if _, err := tx.Exec(ctx, `delete from browser_windows where user_id=$1 and external_id is not null and external_id<>''`, owner); err != nil {
			serverError(w, err)
			return
		}
	} else {
		if _, err := tx.Exec(ctx, `delete from browser_windows where user_id=$1 and external_id is not null and external_id<>'' and not (external_id = any($2))`, owner, windowExtIDs); err != nil {
			serverError(w, err)
			return
		}
	}
	if len(groupExtIDs) == 0 {
		if _, err := tx.Exec(ctx, `delete from browser_groups g where g.user_id=$1 and g.external_id is not null and g.external_id<>'' and not exists (select 1 from browser_windows w where w.user_id=g.user_id and w.group_id=g.id)`, owner); err != nil {
			serverError(w, err)
			return
		}
	} else {
		if _, err := tx.Exec(ctx, `delete from browser_groups g where g.user_id=$1 and g.external_id is not null and g.external_id<>'' and not (g.external_id = any($2)) and not exists (select 1 from browser_windows w where w.user_id=g.user_id and w.group_id=g.id)`, owner, groupExtIDs); err != nil {
			serverError(w, err)
			return
		}
	}

	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	s.listBrowserGroups(w, r)
}
