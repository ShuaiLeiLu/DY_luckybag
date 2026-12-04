package main

import (
	"net/url"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
)

func TestServiceConfigurationContract(t *testing.T) {
	root := architectureRoot(t)
	compose := readFile(t, filepath.Join(root, "docker-compose.yml"))
	desktop := readFile(t, filepath.Join(root, "backend", "desktop", "api_origin_local.go"))
	apiSource := readFile(t, filepath.Join(root, "backend", "rust-api", "src", "lib.rs"))
	apiDockerfile := readFile(t, filepath.Join(root, "backend", "rust-api", "Dockerfile"))
	localBuild := readFile(t, filepath.Join(root, "scripts", "build-local-api.ps1"))

	composePort := matchOne(t, compose, `(?m)^\s*PORT:\s*"(\d+)"\s*$`, "compose PORT")
	composeMapping := matchOne(t, compose, `(?m)^\s*-\s*"127\.0\.0\.1:(\d+):(\d+)"\s*$`, "compose port mapping")
	composeDSN := matchOne(t, compose, `(?m)^\s*DATABASE_URL:\s*(\S+)\s*$`, "compose DATABASE_URL")
	composeUser := matchOne(t, compose, `(?m)^\s*POSTGRES_USER:\s*(\S+)\s*$`, "compose POSTGRES_USER")
	composePassword := matchOne(t, compose, `(?m)^\s*POSTGRES_PASSWORD:\s*(\S+)\s*$`, "compose POSTGRES_PASSWORD")
	composeDatabase := matchOne(t, compose, `(?m)^\s*POSTGRES_DB:\s*(\S+)\s*$`, "compose POSTGRES_DB")

	desktopPort := matchOne(t, desktop, `(?m)^const apiOrigin = "http://127\.0\.0\.1:(\d+)"\s*$`, "desktop local apiOrigin")
	apiPort := matchOne(t, apiSource, `DEFAULT_PORT:\s*u16\s*=\s*(\d+)`, "API default PORT")
	apiDSN := matchOne(t, apiSource, `DEFAULT_DATABASE_URL:\s*&str\s*=\s*"([^"]+)"`, "API default DATABASE_URL")
	dockerfilePort := matchOne(t, apiDockerfile, `(?m)^EXPOSE\s+(\d+)\s*$`, "API Dockerfile EXPOSE")
	if !strings.Contains(localBuild, "$service.build.dockerfile") || !strings.Contains(localBuild, "--network=none") {
		t.Error("offline build must use the Compose Dockerfile without build network access")
	}
	if !strings.Contains(compose, `test: ["CMD", "/zhisuan-api", "healthcheck"]`) {
		t.Error("Compose must check API health before reporting readiness")
	}
	var metadata struct{ Version string }
	readJSON(t, filepath.Join(root, "mygo.json"), &metadata)
	if !strings.Contains(strings.ReplaceAll(compose, "\r\n", "\n"), "image: zhisuan-api:"+metadata.Version+"\n") {
		t.Error("Rust API image tag must use the desktop package version")
	}

	ports := map[string]string{
		"desktop apiOrigin":      desktopPort[1],
		"API default PORT":       apiPort[1],
		"API Dockerfile":         dockerfilePort[1],
		"compose host mapping":   composeMapping[1],
		"compose container port": composeMapping[2],
	}
	for name, port := range ports {
		if port != composePort[1] {
			t.Errorf("%s port = %s, want compose PORT %s", name, port, composePort[1])
		}
	}

	if composeDSN[1] != apiDSN[1] {
		t.Errorf("API default DATABASE_URL = %q, want compose DATABASE_URL %q", apiDSN[1], composeDSN[1])
	}
	dsn, err := url.Parse(apiDSN[1])
	if err != nil {
		t.Fatalf("parse API default DATABASE_URL: %v", err)
	}
	if dsn.Scheme != "postgres" || dsn.Hostname() != "postgres" || dsn.Port() != "5432" {
		t.Errorf("API default DATABASE_URL must target postgres:5432, got %q", apiDSN[1])
	}
	password, ok := dsn.User.Password()
	if !ok {
		t.Fatalf("API default DATABASE_URL has no password: %q", apiDSN[1])
	}
	if dsn.User.Username() != composeUser[1] {
		t.Errorf("API default database user = %q, want compose POSTGRES_USER %q", dsn.User.Username(), composeUser[1])
	}
	if password != composePassword[1] {
		t.Errorf("API default database password does not match compose POSTGRES_PASSWORD")
	}
	if strings.TrimPrefix(dsn.Path, "/") != composeDatabase[1] {
		t.Errorf("API default database = %q, want compose POSTGRES_DB %q", strings.TrimPrefix(dsn.Path, "/"), composeDatabase[1])
	}
}

func matchOne(t *testing.T, source, pattern, label string) []string {
	t.Helper()
	match := regexp.MustCompile(pattern).FindStringSubmatch(source)
	if match == nil {
		t.Fatalf("%s pattern not found: %s", label, pattern)
	}
	return match
}
