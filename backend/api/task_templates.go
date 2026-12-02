package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"strconv"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
)

type templateReferenceReader interface {
	QueryRow(context.Context, string, ...any) pgx.Row
}

const resolveTemplateReferenceSQL = `from task_templates t where t.username=$1 and
        (t.id=$3 or t.template_ref=$2 or exists (
            select 1 from task_template_aliases a where a.username=t.username and a.template_id=t.id and a.reference=$2
        )) order by (t.id=$3), t.id limit 1`

func restTemplateReference(config map[string]any) string {
	field, _ := config["cycleRestTaskTemplateId"].(map[string]any)
	switch value := field["value"].(type) {
	case string:
		return value
	case json.Number:
		return value.String()
	default:
		return ""
	}
}

type localBagRestTemplate struct {
	ID     int64           `json:"id,omitempty"`
	Name   string          `json:"name"`
	Config json.RawMessage `json:"config"`
}

func decodeLocalBagConfig(raw json.RawMessage) (map[string]any, error) {
	var config map[string]any
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.UseNumber()
	if err := decoder.Decode(&config); err != nil {
		return nil, err
	}
	if config == nil {
		return nil, errors.New("missing task configuration")
	}
	return config, nil
}

func loadLocalRestTemplate(ctx context.Context, db templateReferenceReader, username string, config map[string]any) (*localBagRestTemplate, error) {
	mode, _ := config["cycleRestType"].(map[string]any)
	reference := restTemplateReference(config)
	if bagJSONNumber(mode["value"]) != 3 || reference == "" {
		return nil, nil
	}
	id, _ := readID(reference)
	var template localBagRestTemplate
	err := db.QueryRow(ctx, "select t.id,t.name,t.payload "+resolveTemplateReferenceSQL, username, reference, id).
		Scan(&template.ID, &template.Name, &template.Config)
	if errors.Is(err, pgx.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	template.Config, err = normalizeLegacyTaskTemplate(template.Config, template.Name == "原有配置")
	if err != nil {
		return nil, err
	}
	if _, err := decodeLocalBagConfig(template.Config); err != nil {
		return nil, nil
	}
	return &template, nil
}

type taskTemplate struct {
	ID        int64           `json:"id"`
	Reference string          `json:"reference"`
	Aliases   []string        `json:"aliases,omitempty"`
	Name      string          `json:"name"`
	Payload   json.RawMessage `json:"payload"`
	Revision  int             `json:"revision"`
	CreatedAt time.Time       `json:"createdAt"`
	UpdatedAt time.Time       `json:"updatedAt"`
}

func scanTemplate(row pgx.Row, includeAliases bool) (taskTemplate, error) {
	var template taskTemplate
	columns := []any{&template.ID, &template.Name, &template.Payload, &template.Revision, &template.CreatedAt, &template.UpdatedAt, &template.Reference}
	if includeAliases {
		columns = append(columns, &template.Aliases)
	}
	err := row.Scan(columns...)
	if err == nil {
		template.Payload, err = normalizeLegacyTaskTemplate(template.Payload, template.Name == "原有配置")
	}
	return template, err
}

const templateColumns = "id,name,payload,revision,created_at,updated_at,template_ref"

const templateAliasesSQL = `array(select a.reference from task_template_aliases a
        where a.username=t.username and a.template_id=t.id order by a.reference)`

func (s *server) templateList(w http.ResponseWriter, r *http.Request) {
	if err := s.ensureBuiltinTaskTemplates(r.Context(), currentUser(r)); err != nil {
		serverError(w, err)
		return
	}
	rows, err := s.db.Query(r.Context(), "select "+templateColumns+","+templateAliasesSQL+" from task_templates t where username=$1 order by updated_at desc,id desc", who(r))
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	templates := make([]taskTemplate, 0)
	for rows.Next() {
		template, err := scanTemplate(rows, true)
		if err != nil {
			serverError(w, err)
			return
		}
		templates = append(templates, template)
	}
	if err := rows.Err(); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: templates})
}

func (s *server) templateSave(w http.ResponseWriter, r *http.Request) {
	values := body(r)
	name, _ := values["name"].(string)
	name = strings.TrimSpace(name)
	if name == "" || len([]rune(name)) > 120 || strings.ContainsRune(name, 0) {
		write(w, response{Code: 400, Message: "请输入 1–120 字的模板名称"})
		return
	}
	payload := values["payload"]
	if payload == nil {
		payload = map[string]any{}
	}
	data, err := json.Marshal(payload)
	if err != nil {
		write(w, response{Code: 400, Message: "无效的模板内容"})
		return
	}
	ctx, username := r.Context(), who(r)
	var row pgx.Row
	var id int64
	var expectedRevision *int32
	if values["id"] == nil {
		row = s.db.QueryRow(ctx, "insert into task_templates(username,name,payload) values($1,$2,$3) returning "+templateColumns, username, name, json.RawMessage(data))
	} else {
		var ok bool
		id, ok = readID(values["id"])
		if !ok {
			write(w, response{Code: 400, Message: "无效的模板编号"})
			return
		}
		if value := values["revision"]; value != nil {
			parsed, err := strconv.ParseInt(fmt.Sprint(value), 10, 32)
			if err != nil || parsed < 1 {
				write(w, response{Code: 400, Message: "无效的模板版本"})
				return
			}
			revision := int32(parsed)
			expectedRevision = &revision
		}
		row = s.db.QueryRow(ctx, `update task_templates set name=$1,payload=$2,revision=revision+1,updated_at=now()
			where id=$3 and username=$4 and ($5::integer is null or revision=$5) returning `+templateColumns,
			name, json.RawMessage(data), id, username, expectedRevision)
	}
	template, err := scanTemplate(row, false)
	if errors.Is(err, pgx.ErrNoRows) {
		if expectedRevision != nil {
			var exists bool
			if err := s.db.QueryRow(ctx, "select exists(select 1 from task_templates where id=$1 and username=$2)", id, username).Scan(&exists); err != nil {
				serverError(w, err)
				return
			}
			if exists {
				write(w, response{Code: 409, Message: "模板已在其他窗口修改，请刷新后重试"})
				return
			}
		}
		write(w, response{Code: 404, Message: "模板不存在"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: template})
}

func (s *server) templateDelete(w http.ResponseWriter, r *http.Request) {
	id, ok := readID(body(r)["id"])
	if !ok {
		write(w, response{Code: 400, Message: "无效的模板编号"})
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
	var exists, hasOther bool
	if err := tx.QueryRow(ctx, `select
		exists(select 1 from task_templates where username=$1 and id=$2),
		exists(select 1 from task_templates where username=$1 and id<>$2)`,
		user.UserName, id).Scan(&exists, &hasOther); err != nil {
		serverError(w, err)
		return
	}
	if !exists {
		write(w, response{Code: 404, Message: "模板不存在"})
		return
	}
	if !hasOther {
		write(w, response{Code: 409, Message: "至少需要保留一个任务模板"})
		return
	}
	if _, err := tx.Exec(ctx, `update browser_windows set task_template_id=(
		select id from task_templates where username=$3 and id<>$2 order by updated_at desc,id desc limit 1
	) where user_id=$1 and task_template_id=$2`, user.UserID, id, user.UserName); err != nil {
		serverError(w, err)
		return
	}
	if _, err := tx.Exec(ctx, "delete from task_templates where id=$1 and username=$2", id, user.UserName); err != nil {
		serverError(w, err)
		return
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200})
}

func (s *server) templateDuplicate(w http.ResponseWriter, r *http.Request) {
	values := body(r)
	id, ok := readID(values["id"])
	if !ok {
		write(w, response{Code: 400, Message: "无效的模板编号"})
		return
	}
	var name *string
	if value := values["name"]; value != nil {
		requested, valid := value.(string)
		requested = strings.TrimSpace(requested)
		if !valid || requested == "" || !historyText(requested, 120) {
			write(w, response{Code: 400, Message: "请输入 1–120 字的模板名称"})
			return
		}
		name = &requested
	}
	ctx, username := r.Context(), who(r)
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	source, err := scanTemplate(tx.QueryRow(ctx, "select "+templateColumns+" from task_templates where id=$1 and username=$2 for share", id, username), false)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 404, Message: "模板不存在"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	copied, err := scanTemplate(tx.QueryRow(ctx, `insert into task_templates(username,name,payload)
		values($1,coalesce($2::text,left($3,117)||'-副本'),$4) returning `+templateColumns,
		username, name, source.Name, source.Payload), false)
	if err != nil {
		serverError(w, err)
		return
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: copied})
}
