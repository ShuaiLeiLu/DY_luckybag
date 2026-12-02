package main

import (
	"errors"
	"fmt"
	"net/http"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
)

type browserGroup struct {
	ID         int64           `json:"id"`
	ExternalID string          `json:"externalId,omitempty"`
	Name       string          `json:"name"`
	Windows    []browserWindow `json:"windows"`
}

type browserWindow struct {
	ID                        int64    `json:"id"`
	ExternalID                string   `json:"externalId,omitempty"`
	Seq                       int      `json:"seq,omitempty"`
	Name                      string   `json:"name"`
	TemplateID                *int64   `json:"templateId,omitempty"`
	TemplateName              *string  `json:"templateName,omitempty"`
	WalletDiamonds            string   `json:"walletDiamonds"`
	LotteryParticipationCount int64    `json:"lotteryParticipationCount"`
	WinningCount              int64    `json:"winningCount"`
	TotalDiamonds             int64    `json:"totalDiamonds"`
	SpendDiamond              int64    `json:"spendDiamond"`
	RedBagParticipationCount  int64    `json:"redBagParticipationCount"`
	RedBagWinningCount        int64    `json:"redBagWinningCount"`
	RedBagTotalDiamonds       int64    `json:"redBagTotalDiamonds"`
	RedBagSpendDiamond        int64    `json:"redBagSpendDiamond"`
	ExceptionTags             []string `json:"exceptionTags"`
}

func (s *server) listBrowserGroups(w http.ResponseWriter, r *http.Request) {
	exceptionTags, err := s.readExceptionTags(r.Context(), who(r))
	if err != nil {
		serverError(w, err)
		return
	}
	rows, err := s.db.Query(r.Context(), `select g.id,coalesce(g.external_id,''),g.name,
		b.id,coalesce(b.external_id,''),coalesce(b.seq,0),b.name,t.id,t.name,
		coalesce(b.wallet_diamonds,0)::text,
		0::bigint,0::bigint,0::bigint,0::bigint,
		0::bigint,0::bigint,0::bigint,0::bigint
		from browser_groups g left join browser_windows b on b.user_id=g.user_id and b.group_id=g.id
		left join task_templates t on t.id=b.task_template_id and t.username=$2
		where g.user_id=$1 order by g.name,g.id,b.seq,b.name,b.id`, currentUser(r).UserID, who(r))
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	groups := []browserGroup{}
	for rows.Next() {
		var group browserGroup
		var windowID *int64
		var windowExternalID string
		var windowSeq int
		var windowName *string
		var templateID *int64
		var templateName *string
		var walletDiamonds string
		var lotteryParticipationCount, winningCount, totalDiamonds, spendDiamond int64
		var redBagParticipationCount, redBagWinningCount, redBagTotalDiamonds, redBagSpendDiamond int64
		if err := rows.Scan(&group.ID, &group.ExternalID, &group.Name, &windowID, &windowExternalID, &windowSeq, &windowName, &templateID, &templateName,
			&walletDiamonds, &lotteryParticipationCount, &winningCount, &totalDiamonds, &spendDiamond,
			&redBagParticipationCount, &redBagWinningCount, &redBagTotalDiamonds, &redBagSpendDiamond); err != nil {
			serverError(w, err)
			return
		}
		if len(groups) == 0 || groups[len(groups)-1].ID != group.ID {
			group.Windows = []browserWindow{}
			groups = append(groups, group)
		}
		if windowID != nil {
			current := &groups[len(groups)-1]
			current.Windows = append(current.Windows, browserWindow{
				ID: *windowID, ExternalID: windowExternalID, Seq: windowSeq, Name: *windowName,
				TemplateID: templateID, TemplateName: templateName,
				WalletDiamonds:            walletDiamonds,
				LotteryParticipationCount: lotteryParticipationCount,
				WinningCount:              winningCount,
				TotalDiamonds:             totalDiamonds,
				SpendDiamond:              spendDiamond,
				RedBagParticipationCount:  redBagParticipationCount,
				RedBagWinningCount:        redBagWinningCount,
				RedBagTotalDiamonds:       redBagTotalDiamonds,
				RedBagSpendDiamond:        redBagSpendDiamond,
				ExceptionTags:             append([]string{}, exceptionTags[*windowID]...),
			})
		}
	}
	if err := rows.Err(); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: groups})
}

func readBrowserWindowIDs(input any) ([]int64, bool) {
	values, ok := input.([]any)
	if !ok || len(values) == 0 {
		return nil, false
	}
	windows := make([]int64, 0, len(values))
	seen := make(map[int64]bool, len(values))
	for _, value := range values {
		id, valid := readID(value)
		if !valid || seen[id] {
			return nil, false
		}
		seen[id] = true
		windows = append(windows, id)
	}
	return windows, true
}

func (s *server) bindWindowTaskTemplate(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	template, validTemplate := readID(input["templateId"])
	windows, validWindows := readBrowserWindowIDs(input["windowIds"])
	if !validTemplate || !validWindows {
		write(w, response{Code: 400, Message: "请选择任务模板和账号窗口"})
		return
	}
	ctx := r.Context()
	user := currentUser(r)
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	if err := lockTemplateOwner(ctx, tx, user.UserID); err != nil {
		serverError(w, err)
		return
	}
	tag, err := tx.Exec(ctx, `update browser_windows set task_template_id=$3 where user_id=$1 and id=any($2)
		and exists (select 1 from task_templates where username=$4 and id=$3)`, user.UserID, windows, template, user.UserName)
	if err != nil {
		serverError(w, err)
		return
	}
	if tag.RowsAffected() != int64(len(windows)) {
		write(w, response{Code: 404, Message: "任务模板或账号窗口不存在"})
		return
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200})
}

func browserName(input any) (string, bool) {
	name, _ := input.(string)
	name = strings.TrimSpace(name)
	return name, name != "" && utf8.RuneCountInString(name) <= 80 && strings.IndexFunc(name, unicode.IsControl) < 0
}

func browserRecordResult(w http.ResponseWriter, id int64, err error, conflict string) {
	var dbErr *pgconn.PgError
	switch {
	case err == nil:
		write(w, response{Code: 200, Data: map[string]int64{"id": id}})
	case errors.Is(err, pgx.ErrNoRows):
		write(w, response{Code: 404, Message: "没有找到对应的分组或窗口"})
	case errors.As(err, &dbErr) && (dbErr.Code == "23505" || dbErr.Code == "23503"):
		write(w, response{Code: 409, Message: conflict})
	default:
		serverError(w, err)
	}
}

func (s *server) saveBrowserGroup(w http.ResponseWriter, r *http.Request) {
	values := body(r)
	name, validName := browserName(values["name"])
	id, validID := readID(values["id"])
	if !validName || (values["id"] != nil && !validID) {
		write(w, response{Code: 400, Message: "请输入 1–80 个字符的分组名称"})
		return
	}
	var err error
	owner := currentUser(r).UserID
	if validID {
		err = s.db.QueryRow(r.Context(), `update browser_groups set name=$3 where user_id=$1 and id=$2 returning id`, owner, id, name).Scan(&id)
	} else {
		err = s.db.QueryRow(r.Context(), `insert into browser_groups(user_id,name) values($1,$2) returning id`, owner, name).Scan(&id)
	}
	browserRecordResult(w, id, err, "分组名称已存在")
}

func (s *server) removeBrowserGroup(w http.ResponseWriter, r *http.Request) {
	id, ok := readID(body(r)["id"])
	if !ok {
		write(w, response{Code: 400, Message: "请选择要移除的分组"})
		return
	}
	err := s.db.QueryRow(r.Context(), `delete from browser_groups where user_id=$1 and id=$2 returning id`, currentUser(r).UserID, id).Scan(&id)
	browserRecordResult(w, id, err, "请先将分组中的窗口移到其他分组或移除")
}

func (s *server) saveBrowserWindow(w http.ResponseWriter, r *http.Request) {
	values := body(r)
	name, validName := browserName(values["name"])
	groupID, validGroup := readID(values["groupId"])
	id, validID := readID(values["id"])
	if !validName || !validGroup || (values["id"] != nil && !validID) {
		write(w, response{Code: 400, Message: "请选择分组并输入 1–80 个字符的窗口名称"})
		return
	}
	owner := currentUser(r).UserID
	var err error
	if validID {
		err = s.db.QueryRow(r.Context(), `update browser_windows b set name=$4,group_id=g.id from browser_groups g
			where b.user_id=$1 and b.id=$2 and g.user_id=b.user_id and g.id=$3 returning b.id`, owner, id, groupID, name).Scan(&id)
	} else {
		err = s.db.QueryRow(r.Context(), `insert into browser_windows(user_id,group_id,name)
			select user_id,id,$3 from browser_groups where user_id=$1 and id=$2 returning id`, owner, groupID, name).Scan(&id)
	}
	browserRecordResult(w, id, err, "窗口名称已存在，或分组已移除")
}

func (s *server) removeBrowserWindow(w http.ResponseWriter, r *http.Request) {
	id, ok := readID(body(r)["id"])
	if !ok {
		write(w, response{Code: 400, Message: "请选择要移除的窗口"})
		return
	}
	err := s.db.QueryRow(r.Context(), `delete from browser_windows where user_id=$1 and id=$2 returning id`, currentUser(r).UserID, id).Scan(&id)
	browserRecordResult(w, id, err, "")
}

func (s *server) browserWindowProfile(w http.ResponseWriter, r *http.Request) {
	id, valid := readID(body(r)["windowId"])
	if !valid {
		write(w, response{Code: 400, Message: "请选择要打开的浏览器窗口"})
		return
	}
	var profile, externalID string
	var seq int
	err := s.db.QueryRow(r.Context(), `select profile_id::text,coalesce(external_id,''),coalesce(seq,0) from browser_windows where user_id=$1 and id=$2`, currentUser(r).UserID, id).Scan(&profile, &externalID, &seq)
	if err != nil {
		browserRecordResult(w, id, err, "")
		return
	}
	result := map[string]any{"profileId": profile}
	if externalID != "" {
		result["externalId"] = externalID
	}
	if seq > 0 {
		result["seq"] = seq
	}
	write(w, response{Code: 200, Data: result})
}

func (s *server) updateBrowserWallet(w http.ResponseWriter, r *http.Request) {
	values := body(r)
	id, valid := readID(values["windowId"])
	if !valid {
		write(w, response{Code: 400, Message: "请选择账号窗口"})
		return
	}
	raw, _ := values["diamonds"].(string)
	raw = strings.TrimSpace(raw)
	if raw == "" {
		if num, ok := values["diamonds"].(float64); ok && num >= 0 {
			raw = strings.TrimRight(strings.TrimRight(fmt.Sprintf("%.2f", num), "0"), ".")
		}
	}
	if raw == "" {
		raw = "0"
	}
	tag, err := s.db.Exec(r.Context(), `update browser_windows set wallet_diamonds=$3::numeric where user_id=$1 and id=$2`, currentUser(r).UserID, id, raw)
	if err != nil {
		serverError(w, err)
		return
	}
	if tag.RowsAffected() == 0 {
		write(w, response{Code: 404, Message: "没有找到对应的账号窗口"})
		return
	}
	write(w, response{Code: 200})
}
