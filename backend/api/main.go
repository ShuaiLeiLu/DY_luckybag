package main

import (
	"context"
	"log"
	"net/http"
	"os"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"
)

type server struct {
	db *pgxpool.Pool
}
type response struct {
	Code    int    `json:"code"`
	Message string `json:"message,omitempty"`
	Data    any    `json:"data"`
}

func main() {
	if len(os.Args) == 2 && os.Args[1] == "healthcheck" {
		client := &http.Client{Timeout: 2 * time.Second}
		result, err := client.Get("http://127.0.0.1:" + getenv("PORT", "8788") + "/health")
		if err != nil {
			os.Exit(1)
		}
		result.Body.Close()
		if result.StatusCode != http.StatusOK {
			os.Exit(1)
		}
		return
	}
	ctx := context.Background()
	dsn := getenv("DATABASE_URL", "postgres://zhisuan:zhisuan@postgres:5432/zhisuan")
	var pool *pgxpool.Pool
	var err error
	for attempt := 1; attempt <= 30; attempt++ {
		pool, err = pgxpool.New(ctx, dsn)
		if err == nil {
			pingContext, cancel := context.WithTimeout(ctx, 2*time.Second)
			err = pool.Ping(pingContext)
			cancel()
			if err == nil {
				break
			}
			pool.Close()
			pool = nil
		}
		log.Printf("waiting for PostgreSQL (%d/30)", attempt)
		time.Sleep(2 * time.Second)
	}
	if err != nil || pool == nil {
		log.Fatal("postgres unavailable: ", err)
	}
	defer pool.Close()
	s := &server{db: pool}
	if err := s.migrate(ctx); err != nil {
		log.Fatal(err)
	}
	activatedAt := time.Now()
	if err := s.tickTaskSchedules(ctx, time.Time{}, activatedAt); err != nil {
		log.Fatal(err)
	}
	if err := s.activateFeishuDailyReports(ctx, activatedAt); err != nil {
		log.Fatal(err)
	}
	go s.runDailyScheduler(ctx)
	go s.runTaskSchedules(ctx, activatedAt)
	go s.runScheduleFeishuNotices(ctx)
	go s.runFeishuDailyReports(ctx)
	go s.runLocalBagTasks(ctx)
	mux := http.NewServeMux()
	mux.HandleFunc("/health", s.health)
	mux.HandleFunc("/api/", s.api)
	addr := ":" + getenv("PORT", "8788")
	log.Printf("zhisuan local Go API listening on %s", addr)
	httpServer := &http.Server{Addr: addr, Handler: withJSON(mux), ReadHeaderTimeout: 5 * time.Second, ReadTimeout: 15 * time.Second, WriteTimeout: 30 * time.Second, IdleTimeout: 60 * time.Second}
	log.Fatal(httpServer.ListenAndServe())
}

func (s *server) health(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodGet {
		w.Header().Set("Allow", "GET")
		write(w, response{Code: 405})
		return
	}
	pingContext, cancel := context.WithTimeout(r.Context(), 2*time.Second)
	defer cancel()
	if err := s.db.Ping(pingContext); err != nil {
		write(w, response{Code: 503, Message: "本地数据库未就绪"})
		return
	}
	write(w, response{Code: 200, Data: map[string]any{"ok": true, "service": "zhisuan-local-go", "database": "postgresql"}})
}
