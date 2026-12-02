package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strconv"
	"strings"

	"github.com/jackc/pgx/v5"
)

const templateArchiveFormat = "zhisuan-local.templates"
const legacyTemplateKey = "douyin_lottery_task_templates"
const templateArchiveVersion = 2
const maxTemplateArchiveEntries = 100
const maxTemplateArchiveBytes = 1 << 20

type templateArchiveEntry struct {
	ID      string          `json:"id,omitempty"`
	Aliases []string        `json:"aliases,omitempty"`
	Name    string          `json:"name"`
	Payload json.RawMessage `json:"payload"`
}

type templateArchive struct {
	Format    string                 `json:"format"`
	Version   int                    `json:"version"`
	Templates []templateArchiveEntry `json:"templates"`
}

func parseTemplateArchive(raw []byte) (templateArchive, string) {
	raw = bytes.TrimSpace(bytes.TrimPrefix(raw, []byte("\xef\xbb\xbf")))
	var archive templateArchive
	if len(raw) == 0 {
		return archive, "模板文件为空"
	}
	if raw[0] == '[' {
		return parseLegacyTemplates(raw)
	}
	var envelope map[string]json.RawMessage
	if json.Unmarshal(raw, &envelope) != nil || envelope == nil {
		return archive, "文件不是受支持的模板备份"
	}
	if legacy, exists := envelope[legacyTemplateKey]; exists {
		if _, hasFormat := envelope["format"]; hasFormat {
			return archive, "文件包含冲突的模板格式"
		}
		return parseLegacyTemplates(legacy)
	}
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.DisallowUnknownFields()
	if decoder.Decode(&archive) != nil || archive.Format != templateArchiveFormat || (archive.Version != 1 && archive.Version != templateArchiveVersion) {
		return archive, "文件不是受支持的智算本地模板备份"
	}
	return validateTemplateArchive(archive)
}

func parseLegacyTemplates(raw []byte) (templateArchive, string) {
	archive := templateArchive{Format: templateArchiveFormat, Version: 1}
	var legacy []struct {
		ID     json.RawMessage `json:"id"`
		Name   string          `json:"name"`
		Config json.RawMessage `json:"config"`
	}
	if json.Unmarshal(raw, &legacy) != nil {
		return archive, "旧版模板须为 JSON 数组"
	}
	if len(legacy) == 0 || len(legacy) > maxTemplateArchiveEntries {
		return archive, "每份备份须包含 1–100 个模板"
	}
	archive.Templates = make([]templateArchiveEntry, 0, len(legacy))
	for index, entry := range legacy {
		config := bytes.TrimSpace(entry.Config)
		if len(config) == 0 || config[0] != '{' {
			return archive, fmt.Sprintf("第 %d 个旧版模板缺少 config 对象", index+1)
		}
		var id string
		_ = json.Unmarshal(entry.ID, &id)
		archive.Templates = append(archive.Templates, templateArchiveEntry{ID: id, Name: entry.Name, Payload: config})
	}
	return validateTemplateArchive(archive)
}

func validateTemplateArchive(archive templateArchive) (templateArchive, string) {
	if len(archive.Templates) == 0 || len(archive.Templates) > maxTemplateArchiveEntries {
		return archive, "每份备份须包含 1–100 个模板"
	}
	seen := make(map[string]struct{})
	for index := range archive.Templates {
		entry := &archive.Templates[index]
		entry.Name = strings.TrimSpace(entry.Name)
		if entry.Name == "" || !historyText(entry.Name, 120) || len(entry.Payload) == 0 {
			return archive, fmt.Sprintf("第 %d 个模板缺少有效名称或内容", index+1)
		}
		if archive.Version == templateArchiveVersion && entry.ID == "" {
			return archive, fmt.Sprintf("第 %d 个模板缺少备份编号", index+1)
		}
		for _, reference := range entry.references() {
			if strings.TrimSpace(reference) == "" || !historyText(reference, 120) {
				return archive, fmt.Sprintf("第 %d 个模板的备份编号无效", index+1)
			}
			if _, exists := seen[reference]; exists {
				return archive, "模板备份含有重复编号"
			}
			seen[reference] = struct{}{}
		}
	}
	return archive, ""
}

func (entry templateArchiveEntry) references() []string {
	if entry.ID == "" {
		return entry.Aliases
	}
	return append([]string{entry.ID}, entry.Aliases...)
}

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

func portableTemplatePayload(payload json.RawMessage, references map[string]string) (json.RawMessage, error) {
	config, err := decodeLocalBagConfig(payload)
	if err != nil {
		return payload, nil
	}
	current := restTemplateReference(config)
	portable, found := references[current]
	if !found {
		id, numeric := readID(current)
		if !numeric {
			return payload, nil
		}
		portable = references[strconv.FormatInt(id, 10)]
	}
	if portable == current {
		return payload, nil
	}
	field, _ := config["cycleRestTaskTemplateId"].(map[string]any)
	field["value"] = portable
	return json.Marshal(config)
}

func (s *server) exportTemplates(w http.ResponseWriter, request *http.Request) {
	rows, err := s.db.Query(request.Context(), `select id,template_ref,name,payload,`+templateAliasesSQL+`
        from task_templates t where username=$1 order by id limit $2`, who(request), maxTemplateArchiveEntries+1)
	if err != nil {
		serverError(w, err)
		return
	}
	defer rows.Close()
	archive := templateArchive{Format: templateArchiveFormat, Version: templateArchiveVersion}
	references := make(map[string]string)
	usedBytes := 0
	for rows.Next() {
		var id int64
		var entry templateArchiveEntry
		if err := rows.Scan(&id, &entry.ID, &entry.Name, &entry.Payload, &entry.Aliases); err != nil {
			serverError(w, err)
			return
		}
		references[strconv.FormatInt(id, 10)] = entry.ID
		usedBytes += len(entry.Name) + len(entry.Payload)
		if usedBytes > maxTemplateArchiveBytes || len(archive.Templates) == maxTemplateArchiveEntries {
			write(w, response{Code: 413, Message: "模板超过单份备份上限（100 个或 1 MiB）"})
			return
		}
		archive.Templates = append(archive.Templates, entry)
	}
	if err := rows.Err(); err != nil {
		serverError(w, err)
		return
	}
	if len(archive.Templates) == 0 {
		write(w, response{Code: 404, Message: "当前账号没有可备份的模板"})
		return
	}
	for _, entry := range archive.Templates {
		for _, reference := range entry.references() {
			references[reference] = reference
		}
	}
	for index := range archive.Templates {
		entry := &archive.Templates[index]
		entry.Payload, err = portableTemplatePayload(entry.Payload, references)
		if err != nil {
			serverError(w, err)
			return
		}
	}
	data, err := json.Marshal(archive)
	if err != nil {
		serverError(w, err)
		return
	}
	if len(data)+1 > maxTemplateArchiveBytes {
		write(w, response{Code: 413, Message: "模板备份超过 1 MiB"})
		return
	}
	write(w, response{Code: 200, Data: json.RawMessage(data)})
}

func (s *server) importTemplates(w http.ResponseWriter, request *http.Request) {
	raw, err := io.ReadAll(request.Body)
	if err != nil {
		write(w, response{Code: 400, Message: "无法读取模板备份，或文件超过 1 MiB"})
		return
	}
	archive, problem := parseTemplateArchive(raw)
	if problem != "" {
		write(w, response{Code: 400, Message: problem})
		return
	}
	ctx := request.Context()
	transaction, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer transaction.Rollback(ctx)
	if _, err := transaction.Exec(ctx, `select id from users where id=$1 for update`, currentUser(request).UserID); err != nil {
		serverError(w, err)
		return
	}
	var inserted int64
	references := make(map[string]string)
	for _, entry := range archive.Templates {
		for _, reference := range entry.references() {
			references[reference] = reference
		}
	}
	for _, entry := range archive.Templates {
		originalPayload := entry.Payload
		entry.Payload, err = portableTemplatePayload(entry.Payload, references)
		if err != nil {
			serverError(w, err)
			return
		}
		added, err := importTemplateEntry(ctx, transaction, who(request), entry, originalPayload)
		if errors.Is(err, errTemplateReferenceConflict) {
			write(w, response{Code: 409, Message: "备份中的模板编号已用于不同模板，现有模板未被覆盖"})
			return
		}
		if err != nil {
			serverError(w, err)
			return
		}
		if added {
			inserted++
		}
	}
	if err := transaction.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: map[string]int64{"inserted": inserted, "duplicates": int64(len(archive.Templates)) - inserted}})
}

var errTemplateReferenceConflict = errors.New("template reference already belongs to a different template")

func importTemplateEntry(ctx context.Context, tx pgx.Tx, username string, entry templateArchiveEntry, originalPayload json.RawMessage) (bool, error) {
	references := entry.references()
	var id int64
	if len(references) > 0 {
		var matches int
		var equal bool
		err := tx.QueryRow(ctx, `select count(*), coalesce(min(t.id),0),
            coalesce(bool_and(t.name=$3 and t.payload=$4::jsonb),true)
            from task_templates t where t.username=$1 and (t.template_ref=any($2::text[]) or exists (
                select 1 from task_template_aliases a where a.username=t.username and a.template_id=t.id and a.reference=any($2::text[])
            ))`, username, references, entry.Name, entry.Payload).Scan(&matches, &id, &equal)
		if err != nil {
			return false, err
		}
		if matches > 1 {
			return false, errTemplateReferenceConflict
		}
		if !equal {
			equal, err = sameTemplateWithRestReference(ctx, tx, username, id, entry)
			if err != nil {
				return false, err
			}
			if !equal {
				return false, errTemplateReferenceConflict
			}
		}
	}
	added := false
	if id == 0 {
		// A version 1 backup may match a template that still has its original local row reference.
		err := tx.QueryRow(ctx, `select id from task_templates
			where username=$1 and name=$2 and payload in($3::jsonb,$4::jsonb) order by id limit 1 for key share`,
			username, entry.Name, entry.Payload, originalPayload).Scan(&id)
		if errors.Is(err, pgx.ErrNoRows) {
			err = tx.QueryRow(ctx, `insert into task_templates(username,name,payload) values($1,$2,$3) returning id`,
				username, entry.Name, entry.Payload).Scan(&id)
			added = true
		}
		if err != nil {
			return false, err
		}
	}
	if len(references) == 0 {
		return added, nil
	}
	_, err := tx.Exec(ctx, `insert into task_template_aliases(username,template_id,reference)
        select t.username,t.id,r.reference from task_templates t cross join unnest($3::text[]) r(reference)
        where t.username=$1 and t.id=$2 and r.reference<>t.template_ref on conflict do nothing`, username, id, references)
	return added, err
}

func sameTemplateWithRestReference(ctx context.Context, tx pgx.Tx, username string, id int64, entry templateArchiveEntry) (bool, error) {
	var current, imported string
	var equal bool
	err := tx.QueryRow(ctx, `select t.name=$3 and case
            when jsonb_typeof(t.payload)='object' and jsonb_typeof($4::jsonb)='object' then
                (t.payload #- '{cycleRestTaskTemplateId,value}')=($4::jsonb #- '{cycleRestTaskTemplateId,value}')
            else false end,
            coalesce(t.payload#>>'{cycleRestTaskTemplateId,value}',''),
            coalesce($4::jsonb#>>'{cycleRestTaskTemplateId,value}','')
        from task_templates t where t.username=$1 and t.id=$2 for key share`, username, id, entry.Name, entry.Payload).
		Scan(&equal, &current, &imported)
	if errors.Is(err, pgx.ErrNoRows) {
		return false, nil
	}
	if err != nil || !equal || current == "" {
		return false, err
	}
	left, err := resolveTemplateReferenceID(ctx, tx, username, current)
	if err != nil {
		return false, err
	}
	if imported == "" {
		_, localNumber := readID(current)
		return localNumber && left == 0, nil
	}
	right, err := resolveTemplateReferenceID(ctx, tx, username, imported)
	return left != 0 && left == right, err
}

type templateReferenceReader interface {
	QueryRow(context.Context, string, ...any) pgx.Row
}

const resolveTemplateReferenceSQL = `from task_templates t where t.username=$1 and
        (t.id=$3 or t.template_ref=$2 or exists (
            select 1 from task_template_aliases a where a.username=t.username and a.template_id=t.id and a.reference=$2
        )) order by (t.id=$3), t.id limit 1`

func resolveTemplateReferenceID(ctx context.Context, db templateReferenceReader, username, reference string) (int64, error) {
	id, _ := readID(reference)
	var found int64
	err := db.QueryRow(ctx, "select t.id "+resolveTemplateReferenceSQL, username, reference, id).Scan(&found)
	if errors.Is(err, pgx.ErrNoRows) {
		return 0, nil
	}
	return found, err
}
