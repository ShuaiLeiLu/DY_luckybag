package main

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestAPIRouteTablePolicy(t *testing.T) {
	wantPublic := map[string]bool{
		"user/register":            true,
		"user/login":               true,
		"user/unbindByCredentials": true,
	}
	wantAuthedNone := map[string]bool{
		"user/logout":      true,
		"user/getUserInfo": true,
	}
	for path, route := range apiRoutes {
		if route.handler == nil {
			t.Errorf("apiRoutes[%q] has no handler", path)
		}
		switch route.body {
		case apiBodyNone, apiBodyJSON:
		default:
			t.Errorf("apiRoutes[%q] has invalid body policy %d", path, route.body)
		}
		if route.public != wantPublic[path] {
			t.Errorf("apiRoutes[%q].public = %v, want %v", path, route.public, wantPublic[path])
		}
		if route.public && route.body != apiBodyNone {
			t.Errorf("apiRoutes[%q] is public but reads a request body", path)
		}
		if !route.public && (route.body == apiBodyNone) != wantAuthedNone[path] {
			t.Errorf("apiRoutes[%q] authenticated apiBodyNone = %v, want %v", path, route.body == apiBodyNone, wantAuthedNone[path])
		}
	}
	for path := range wantPublic {
		if _, ok := apiRoutes[path]; !ok {
			t.Errorf("apiRoutes is missing public route %q", path)
		}
	}
	for path := range wantAuthedNone {
		if _, ok := apiRoutes[path]; !ok {
			t.Errorf("apiRoutes is missing authenticated body-none route %q", path)
		}
	}
}

func TestAPIRouterGuards(t *testing.T) {
	s := &server{}

	req := httptest.NewRequest(http.MethodGet, "/api/user/getUserInfo", nil)
	rec := httptest.NewRecorder()
	s.api(rec, req)
	if rec.Code != http.StatusMethodNotAllowed {
		t.Fatalf("GET /api/ status = %d, want 405", rec.Code)
	}

	req = httptest.NewRequest(http.MethodPost, "/api/user/getUserInfo", strings.NewReader("{}"))
	req.Header.Set("Origin", "https://evil.example")
	rec = httptest.NewRecorder()
	s.api(rec, req)
	if rec.Code != http.StatusForbidden {
		t.Fatalf("cross-origin POST status = %d, want 403", rec.Code)
	}

	req = httptest.NewRequest(http.MethodPost, "/api/unknown/route", nil)
	rec = httptest.NewRecorder()
	s.api(rec, req)
	if rec.Code != http.StatusUnauthorized {
		t.Fatalf("unauthenticated unknown POST status = %d, want 401", rec.Code)
	}
}
