package main

import (
	"errors"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
)

func (s *server) startTask(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	if input["mode"] == liveLotteryMode || input["mode"] == liveRedBagMode {
		s.startLiveLotteryTask(w, r, input)
		return
	}
	if input["mode"] != localBagMode {
		write(w, response{Code: http.StatusNotImplemented, Message: "当前服务支持启动本地测试任务"})
		return
	}
	id, ok := readID(input["templateId"])
	if !ok {
		write(w, response{Code: 400, Message: "请选择已保存的任务模板"})
		return
	}
	user := currentUser(r)
	template, err := scanTemplate(s.db.QueryRow(r.Context(), "select "+templateColumns+" from task_templates where id=$1 and username=$2", id, user.UserName), false)
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 404, Message: "模板不存在"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	task, err := createLocalBagTask(r.Context(), s.db, user, template, time.Now(), nil, nil, nil)
	if errors.Is(err, errLocalBagConfig) {
		write(w, response{Code: 400, Message: "模板内容必须是 JSON 对象"})
		return
	}
	var pgErr *pgconn.PgError
	if errors.As(err, &pgErr) && pgErr.ConstraintName == "test_bag_tasks_manual_running" {
		write(w, response{Code: 409, Message: "已有本地测试任务在运行"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: task})
}

func (s *server) localBagTaskStatus(w http.ResponseWriter, r *http.Request) {
	userID := currentUser(r).UserID
	query := "select " + localTaskColumns + " from test_bag_tasks where user_id=$1"
	args := []any{userID}
	if value, supplied := body(r)["taskId"]; supplied {
		id, ok := readID(value)
		if !ok {
			write(w, response{Code: 400, Message: "无效的测试任务编号"})
			return
		}
		query += " and id=$2"
		args = append(args, id)
	} else {
		query += " and schedule_run_id is null"
	}
	task, err := scanLocalBagTask(s.db.QueryRow(r.Context(), query+" order by id desc limit 1", args...))
	if errors.Is(err, pgx.ErrNoRows) {
		if len(args) == 2 {
			write(w, response{Code: 404, Message: "测试任务不存在"})
		} else {
			write(w, response{Code: 200})
		}
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: task})
}

func (s *server) stopTask(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	if input["mode"] == liveLotteryMode || input["mode"] == liveRedBagMode {
		s.stopLiveLotteryTask(w, r, input)
		return
	}
	if input["mode"] != localBagMode {
		write(w, response{Code: http.StatusNotImplemented, Message: "当前服务支持停止本地测试任务"})
		return
	}
	id, ok := readID(input["taskId"])
	if !ok {
		write(w, response{Code: 400, Message: "无效的测试任务编号"})
		return
	}
	userID := currentUser(r).UserID
	ctx := r.Context()
	tx, err := s.db.Begin(ctx)
	if err != nil {
		serverError(w, err)
		return
	}
	defer tx.Rollback(ctx)
	task, err := scanLocalBagTask(tx.QueryRow(ctx, "select "+localTaskColumns+" from test_bag_tasks where user_id=$1 and id=$2 for update", userID, id))
	if errors.Is(err, pgx.ErrNoRows) {
		write(w, response{Code: 404, Message: "测试任务不存在"})
		return
	}
	if err != nil {
		serverError(w, err)
		return
	}
	if task.Status == "running" {
		if err := persistLocalBagStop(ctx, tx, &task, "manualStop", time.Now()); err != nil {
			serverError(w, err)
			return
		}
	}
	if err := tx.Commit(ctx); err != nil {
		serverError(w, err)
		return
	}
	write(w, response{Code: 200, Data: task})
}
