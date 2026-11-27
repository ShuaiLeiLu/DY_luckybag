package main

import (
	"context"
	_ "embed"
	"encoding/json"

	"github.com/jackc/pgx/v5"
)

//go:embed builtin_task_templates.json
var builtinTaskTemplates string

func lockTemplateOwner(ctx context.Context, tx pgx.Tx, owner int64) error {
	var id int64
	return tx.QueryRow(ctx, "select id from users where id=$1 for no key update", owner).Scan(&id)
}

func (s *server) ensureBuiltinTaskTemplates(ctx context.Context, user localUser) error {
	var exists bool
	if err := s.db.QueryRow(ctx, "select exists(select 1 from task_templates where username=$1)", user.UserName).Scan(&exists); err != nil || exists {
		return err
	}
	tx, err := s.db.Begin(ctx)
	if err != nil {
		return err
	}
	defer tx.Rollback(ctx)
	if err := lockTemplateOwner(ctx, tx, user.UserID); err != nil {
		return err
	}
	// The template list sorts equally dated rows by descending ID.
	if _, err := tx.Exec(ctx, `insert into task_templates(username,name,payload)
		select $1, entry->>'name', ($2::jsonb->'shared') || (entry->'fields')
		from jsonb_array_elements($2::jsonb->'presets') with ordinality as preset(entry, position)
		where not exists (select 1 from task_templates where username=$1)
		order by position desc`, user.UserName, json.RawMessage(builtinTaskTemplates)); err != nil {
		return err
	}
	return tx.Commit(ctx)
}
