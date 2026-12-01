package main

import (
	"encoding/json"
	"log"
	"net/http"
	"os"
)

func withJSON(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		next.ServeHTTP(w, r)
	})
}
func write(w http.ResponseWriter, result response) {
	w.Header().Set("Cache-Control", "no-store")
	w.WriteHeader(result.Code)
	_ = json.NewEncoder(w).Encode(result)
}
func serverError(w http.ResponseWriter, err error) {
	log.Printf("local database operation failed (%T)", err)
	write(w, response{Code: 500, Message: "本地服务暂时不可用"})
}
func getenv(k, d string) string {
	if v := os.Getenv(k); v != "" {
		return v
	}
	return d
}
