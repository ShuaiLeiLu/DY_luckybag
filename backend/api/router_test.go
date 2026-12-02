package main

import "testing"

func TestAPIRouteTablePolicy(t *testing.T) {
	wantPublic := map[string]bool{
		"user/register":            true,
		"user/login":               true,
		"user/unbindByCredentials": true,
	}
	wantRaw := map[string]bool{
		"history/importSQLite": true,
		"templates/import":     true,
	}
	for path, route := range apiRoutes {
		if route.handler == nil {
			t.Errorf("apiRoutes[%q] has no handler", path)
		}
		switch route.body {
		case apiBodyNone, apiBodyJSON, apiBodyRaw:
		default:
			t.Errorf("apiRoutes[%q] has invalid body policy %d", path, route.body)
		}
		if route.public != wantPublic[path] {
			t.Errorf("apiRoutes[%q].public = %v, want %v", path, route.public, wantPublic[path])
		}
		if route.public && route.body != apiBodyNone {
			t.Errorf("apiRoutes[%q] is public but reads a request body", path)
		}
		if (route.body == apiBodyRaw) != wantRaw[path] {
			t.Errorf("apiRoutes[%q].body = %v, want raw = %v", path, route.body, wantRaw[path])
		}
	}
	for path := range wantPublic {
		if _, ok := apiRoutes[path]; !ok {
			t.Errorf("apiRoutes is missing public route %q", path)
		}
	}
	for path := range wantRaw {
		if _, ok := apiRoutes[path]; !ok {
			t.Errorf("apiRoutes is missing raw-body route %q", path)
		}
	}
}
