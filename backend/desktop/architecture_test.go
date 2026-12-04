package main

import (
	"bufio"
	"encoding/json"
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"
	"testing"
)

const architectureFileLineBudget = 800

func architectureRoot(t *testing.T) string {
	t.Helper()
	_, file, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("cannot locate architecture test file")
	}
	root := filepath.Clean(filepath.Join(filepath.Dir(file), "..", ".."))
	if _, err := os.Stat(filepath.Join(root, "mygo.json")); err != nil {
		t.Fatalf("architecture root %s does not contain mygo.json: %v", root, err)
	}
	return root
}

func TestArchitectureLayout(t *testing.T) {
	root := architectureRoot(t)
	for _, name := range []string{
		"frontend/web/index.html",
		"frontend/web/workspace.css",
		"frontend/web/workspace.js",
		"frontend/embed.go",
		"backend/desktop",
		"backend/rust-api/Cargo.toml",
		"mygo.json",
		"docker-compose.yml",
	} {
		if _, err := os.Stat(filepath.Join(root, filepath.FromSlash(name))); err != nil {
			t.Errorf("required architecture path %s: %v", name, err)
		}
	}
	for _, name := range []string{"public", "server", "backend/api"} {
		if _, err := os.Stat(filepath.Join(root, name)); err == nil {
			t.Errorf("legacy top-level directory %s must not return", name)
		}
	}

	var config struct {
		Main string `json:"main"`
	}
	readJSON(t, filepath.Join(root, "mygo.json"), &config)
	if config.Main != "./backend/desktop" {
		t.Errorf("mygo.json main = %q, want ./backend/desktop", config.Main)
	}
	compose := readFile(t, filepath.Join(root, "docker-compose.yml"))
	if !strings.Contains(compose, "dockerfile: backend/rust-api/Dockerfile") {
		t.Error("docker-compose.yml must build the Rust API")
	}
}

func TestArchitectureImports(t *testing.T) {
	root := architectureRoot(t)
	for _, file := range goFiles(t, filepath.Join(root, "backend", "desktop")) {
		for _, imported := range goImports(t, file) {
			if imported == "zhisuan.local/server" || strings.HasPrefix(imported, "zhisuan.local/server/") {
				t.Errorf("%s imports API module %s", file, imported)
			}
		}
	}
}

func TestWorkspaceRouteContract(t *testing.T) {
	root := architectureRoot(t)
	routes := readWorkspaceRoutes(t, filepath.Join(root, "backend", "desktop", "routes.go"))
	if len(routes) == 0 {
		t.Fatal("workspaceRoutes is empty")
	}
	workspaceAPIPaths := make(map[string]bool)

	invoked := frontendInvokeActions(t, filepath.Join(root, "frontend", "web"))
	for action := range invoked {
		if _, ok := routes[action]; !ok {
			t.Errorf("frontend invoke(%q) has no workspaceRoutes entry", action)
		}
	}
	for action := range routes {
		if !invoked[action] {
			t.Errorf("workspaceRoutes[%q] is not invoked by any frontend/web/*.js file", action)
		}
	}

	apiPaths := apiRoutePaths(t, filepath.Join(root, "backend", "rust-api", "src", "lib.rs"))
	for action, route := range routes {
		if !strings.HasPrefix(route, "/api/") {
			t.Errorf("workspaceRoutes[%q] = %q is not an API path", action, route)
			continue
		}
		apiPath := strings.TrimPrefix(route, "/api/")
		workspaceAPIPaths[apiPath] = true
		if !apiPaths[apiPath] {
			t.Errorf("workspaceRoutes[%q] = %s has no API dispatch case %q", action, route, apiPath)
		}
	}

	desktopOnly := map[string]string{
		"browser/clearExceptionTags":           "desktop clears local and BitBrowser exception tags",
		"browser/openAccountBrowser":           "desktop opens the bound browser profile",
		"browser/updateWallet":                 "desktop persists queried wallet diamonds",
		"browser/syncCatalog":                  "desktop syncs BitBrowser groups and windows",
		"manager/assignRoom":                   "desktop workers assign rooms directly",
		"manager/liveAccountObserved":          "desktop reports account observations",
		"manager/liveLotteryRunStatus":         "desktop polls live task status",
		"manager/liveLotteryStatus":            "desktop polls a live task",
		"manager/liveLotteryUpdate":            "desktop advances a live task",
		"manager/startLiveLotteryBatch":        "desktop starts a live batch",
		"manager/startTask":                    "desktop starts a single live task",
		"manager/stopLiveLotteryBatch":         "desktop stops a live batch",
		"manager/stopLiveLotteryWindows":       "desktop removes task windows",
		"manager/stopSelectedLiveLotteryTasks": "desktop stops selected live tasks",
		"manager/stopTask":                     "desktop stops a single live task",
		"notifications/sounds/get":             "desktop reads sound settings for alert playback",
		"taskSchedules/liveDispatch":           "desktop claims scheduled live tasks",
		"user/logout":                          "desktop closes session on exit",
		"v2/addLiveRoom":                       "desktop uploads collected rooms",
		"v2/checkLiveRoom":                     "desktop checks collected rooms",
		"v2/client-config":                     "desktop refreshes online-count config",
		"v2/live-room/online/report":           "desktop reports online counts",
		"v2/live-room/online/targets":          "desktop reads online-count targets",
	}
	for apiPath := range apiPaths {
		if workspaceAPIPaths[apiPath] {
			continue
		}
		if _, ok := desktopOnly[apiPath]; !ok {
			t.Errorf("API route %q is neither in workspaceRoutes nor declared desktop-only", apiPath)
		}
	}
	for apiPath := range desktopOnly {
		if !apiPaths[apiPath] {
			t.Errorf("desktop-only route %q is not present in the API route table", apiPath)
		}
	}
}

func TestWorkspaceBindingContract(t *testing.T) {
	root := architectureRoot(t)
	methods := workspaceMethods(t, filepath.Join(root, "backend", "desktop"))
	callPattern := regexp.MustCompile(`window\.mygo\.call\(\s*['"]Workspace\.([A-Za-z0-9_]+)['"]`)
	dynamicPattern := regexp.MustCompile(`window\.mygo\.call\(\s*` + "`" + `Workspace\.\$\{`)
	called := make(map[string]bool)
	totalCalls := 0
	for _, filename := range frontendFiles(t, filepath.Join(root, "frontend", "web"), "*.js") {
		base := filepath.Base(filename)
		source := readFile(t, filename)
		if dynamicPattern.MatchString(source) {
			t.Errorf("%s uses dynamic Workspace.${...} RPC dispatch; use explicit string literals", base)
		}
		for _, match := range callPattern.FindAllStringSubmatch(source, -1) {
			totalCalls++
			called[match[1]] = true
			if match[1] == "Request" && base != "core-bridge.js" {
				t.Errorf("%s calls Workspace.Request directly; use invoke(action, payload) instead", base)
			}
			if !methods[match[1]] {
				t.Errorf("%s calls Workspace.%s but no such method exists", base, match[1])
			}
		}
	}
	if totalCalls == 0 {
		t.Fatal("frontend/web/*.js has no Workspace bindings")
	}
	for name := range methods {
		if len(name) > 0 && name[0] >= 'A' && name[0] <= 'Z' && !called[name] {
			t.Errorf("exported Workspace.%s is not called by any frontend/web/*.js file; unexport or remove it", name)
		}
	}
}

func TestFrontendAssetsEmbedded(t *testing.T) {
	root := architectureRoot(t)
	source := readFile(t, filepath.Join(root, "frontend", "embed.go"))
	directive := regexp.MustCompile(`(?m)^//go:embed\s+(.+)$`).FindStringSubmatch(source)
	if directive == nil {
		t.Fatal("frontend/embed.go has no go:embed directive")
	}
	var patterns []string
	for _, pattern := range strings.Fields(directive[1]) {
		patterns = append(patterns, strings.TrimPrefix(pattern, "all:"))
	}
	web := filepath.Join(root, "frontend", "web")
	err := filepath.WalkDir(web, func(name string, entry os.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if entry.IsDir() {
			return nil
		}
		relative, err := filepath.Rel(web, name)
		if err != nil {
			return err
		}
		relative = filepath.ToSlash(relative)
		embedded := false
		for _, pattern := range patterns {
			if matched, _ := path.Match(pattern, "web/"+relative); matched {
				embedded = true
				break
			}
		}
		if !embedded {
			t.Errorf("frontend asset %s is not embedded by frontend/embed.go", relative)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

func TestFrontendScriptOrder(t *testing.T) {
	root := architectureRoot(t)
	source := readFile(t, filepath.Join(root, "frontend", "web", "index.html"))
	matches := regexp.MustCompile(`<script[^>]+src="\./([^"]+)"`).FindAllStringSubmatch(source, -1)
	loaded := make([]string, 0, len(matches))
	order := make(map[string]int, len(matches))
	for index, match := range matches {
		loaded = append(loaded, match[1])
		order[match[1]] = index
	}
	wantBefore := []string{
		"workspace-template-config.js",
		"workspace-template-fields.js",
		"core-ui.js",
		"core-bridge.js",
	}
	wantComponents := []string{
		"component-shell.js",
		"component-auth.js",
		"component-collection.js",
		"component-ck-manager.js",
		"component-window-arrangement.js",
		"component-schedules.js",
		"component-task-board-state.js",
		"component-task-board.js",
		"component-templates-form.js",
		"component-templates.js",
		"component-reports.js",
		"component-backpack.js",
		"component-settings.js",
	}
	workspace, ok := order["workspace.js"]
	if !ok {
		t.Fatal("index.html does not load workspace.js")
	}
	bridge, ok := order["core-bridge.js"]
	if !ok {
		t.Fatal("index.html does not load core-bridge.js")
	}
	for _, name := range wantBefore {
		pos, ok := order[name]
		if !ok {
			t.Errorf("index.html does not load %s", name)
		} else if pos >= workspace {
			t.Errorf("%s must load before workspace.js", name)
		}
	}
	for _, name := range wantComponents {
		pos, ok := order[name]
		if !ok {
			t.Errorf("index.html does not load %s", name)
		} else {
			if pos <= bridge {
				t.Errorf("%s must load after core-bridge.js", name)
			}
			if pos >= workspace {
				t.Errorf("%s must load before workspace.js", name)
			}
		}
	}
	for _, filename := range frontendFiles(t, filepath.Join(root, "frontend", "web"), "*.js") {
		base := filepath.Base(filename)
		if _, ok := order[base]; !ok {
			t.Errorf("frontend script %s is not loaded by index.html", base)
		}
	}
	if len(loaded) != len(order) {
		t.Errorf("index.html loads duplicate script entries")
	}
}

func TestFrontendDOMContract(t *testing.T) {
	root := architectureRoot(t)
	html := readFile(t, filepath.Join(root, "frontend", "web", "index.html"))
	ids := make(map[string]bool)
	for _, match := range regexp.MustCompile(`\bid="([A-Za-z0-9_-]+)"`).FindAllStringSubmatch(html, -1) {
		ids[match[1]] = true
	}
	jsIDPatterns := []*regexp.Regexp{
		regexp.MustCompile(`\b(?:id|valueId|titleId|descriptionId|closeButtonId|selectId)\s*:\s*['"]([A-Za-z0-9_-]+)['"]`),
		regexp.MustCompile(`\b(?:num|checkRow|rangeRow|switchRow)\(\s*['"]([A-Za-z0-9_-]+)['"]`),
		regexp.MustCompile(`\brangeRow\([^,]+,[^,]+,\s*['"]([A-Za-z0-9_-]+)['"]\s*,[^,]+,\s*['"]([A-Za-z0-9_-]+)['"]`),
		regexp.MustCompile(`\b(?:checkRow|rangeRow|switchRow)\([^)]*\{\s*id:\s*['"]([A-Za-z0-9_-]+)['"]`),
		regexp.MustCompile(`\[\s*['"]([A-Za-z0-9_-]+)['"]\s*,`),
	}
	for _, filename := range frontendFiles(t, filepath.Join(root, "frontend", "web"), "*.js") {
		source := readFile(t, filename)
		for _, pattern := range jsIDPatterns {
			for _, match := range pattern.FindAllStringSubmatch(source, -1) {
				for _, group := range match[1:] {
					if group != "" {
						ids[group] = true
					}
				}
			}
		}
	}
	if len(ids) == 0 {
		t.Fatal("frontend has no declared element ids")
	}
	getPattern := regexp.MustCompile(`\bget\(\s*['"]([A-Za-z0-9_-]+)['"]\s*\)`)
	for _, filename := range frontendFiles(t, filepath.Join(root, "frontend", "web"), "*.js") {
		base := filepath.Base(filename)
		source := readFile(t, filename)
		for _, match := range getPattern.FindAllStringSubmatch(source, -1) {
			if !ids[match[1]] {
				t.Errorf("%s calls get(%q) but id=%q is not declared in index.html or mounted components", base, match[1], match[1])
			}
		}
	}
}

func TestFrontendFileBudget(t *testing.T) {
	root := architectureRoot(t)
	expectedFiles := []string{
		"frontend/web/workspace-tokens.css",
		"frontend/web/ui-primitives.css",
		"frontend/web/workspace.css",
		"frontend/web/workspace-shell.css",
		"frontend/web/workspace-account-workspace.css",
		"frontend/web/workspace-templates.css",
		"frontend/web/workspace-reports.css",
		"frontend/web/workspace-backpack.css",
		"frontend/web/workspace-window-arrangement.css",
		"frontend/web/workspace-schedules.css",
		"frontend/web/workspace-settings.css",
		"frontend/web/workspace-ck.css",
		"frontend/web/workspace-template-config.js",
		"frontend/web/workspace-template-fields.js",
		"frontend/web/core-ui.js",
		"frontend/web/core-bridge.js",
		"frontend/web/component-shell.js",
		"frontend/web/component-auth.js",
		"frontend/web/component-collection.js",
		"frontend/web/component-ck-manager.js",
		"frontend/web/component-window-arrangement.js",
		"frontend/web/component-schedules.js",
		"frontend/web/component-task-board-state.js",
		"frontend/web/component-task-board.js",
		"frontend/web/component-templates-form.js",
		"frontend/web/component-templates.js",
		"frontend/web/component-reports.js",
		"frontend/web/component-backpack.js",
		"frontend/web/component-settings.js",
		"frontend/web/workspace.js",
	}
	for _, name := range expectedFiles {
		if _, err := os.Stat(filepath.Join(root, filepath.FromSlash(name))); err != nil {
			t.Errorf("frontend budget entry for missing file %s: %v", name, err)
		}
	}
	for _, pattern := range []string{"*.js", "*.css"} {
		files, err := filepath.Glob(filepath.Join(root, "frontend", "web", pattern))
		if err != nil {
			t.Fatal(err)
		}
		for _, filename := range files {
			relative, err := filepath.Rel(root, filename)
			if err != nil {
				t.Fatal(err)
			}
			relative = filepath.ToSlash(relative)
			if lines := countLines(t, filename); lines > architectureFileLineBudget {
				t.Errorf("%s has %d lines, budget %d", relative, lines, architectureFileLineBudget)
			}
		}
	}
}

func TestFrontendStyleOrder(t *testing.T) {
	root := architectureRoot(t)
	source := readFile(t, filepath.Join(root, "frontend", "web", "index.html"))
	matches := regexp.MustCompile(`<link[^>]+href="\./([^"]+\.css)"`).FindAllStringSubmatch(source, -1)
	wantOrder := []string{
		"workspace-tokens.css",
		"ui-primitives.css",
		"workspace.css",
		"workspace-shell.css",
		"workspace-account-workspace.css",
		"workspace-templates.css",
		"workspace-reports.css",
		"workspace-backpack.css",
		"workspace-window-arrangement.css",
		"workspace-schedules.css",
		"workspace-settings.css",
		"workspace-ck.css",
	}
	gotOrder := make([]string, 0, len(matches))
	loaded := make(map[string]bool, len(matches))
	for _, match := range matches {
		gotOrder = append(gotOrder, match[1])
		loaded[match[1]] = true
	}
	if len(gotOrder) != len(wantOrder) {
		t.Fatalf("index.html stylesheet count = %d (%v), want %d (%v)", len(gotOrder), gotOrder, len(wantOrder), wantOrder)
	}
	for i, want := range wantOrder {
		if gotOrder[i] != want {
			t.Errorf("index.html stylesheet[%d] = %q, want %q", i, gotOrder[i], want)
		}
	}
	rootRule := regexp.MustCompile(`(?m)^:root\s*\{`)
	hexColor := regexp.MustCompile(`#[0-9a-fA-F]{3,8}\b`)
	for _, filename := range frontendFiles(t, filepath.Join(root, "frontend", "web"), "*.css") {
		base := filepath.Base(filename)
		if !loaded[base] {
			t.Errorf("frontend stylesheet %s is not loaded by index.html", base)
		}
		if base == "workspace-tokens.css" {
			continue
		}
		css := readFile(t, filename)
		if rootRule.MatchString(css) {
			t.Errorf("%s defines :root; design tokens must stay in workspace-tokens.css", base)
		}
		if found := hexColor.FindString(css); found != "" {
			t.Errorf("%s contains raw hex color %q; define a semantic token in workspace-tokens.css", base, found)
		}
	}
	tokenSource := readFile(t, filepath.Join(root, "frontend", "web", "workspace-tokens.css"))
	for _, required := range []string{"--accent:", "--on-accent:", "--surface:", "--sidebar:", "--canvas:", "--scrim:"} {
		if !strings.Contains(tokenSource, required) {
			t.Errorf("workspace-tokens.css is missing required token %s", required)
		}
	}
}

func TestFrontendDesignRules(t *testing.T) {
	root := architectureRoot(t)
	web := filepath.Join(root, "frontend", "web")
	banned := map[string]*regexp.Regexp{
		"raw rgb/hsl color":            regexp.MustCompile(`\b(?:rgba?|hsla?)\(`),
		"raw gradient":                 regexp.MustCompile(`gradient\(`),
		"drop-shadow or text-shadow":   regexp.MustCompile(`(?:drop|text)-shadow`),
		"font weight not 400/500/600":  regexp.MustCompile(`font-weight:\s*(?:[123789]\d\d|bold|bolder|lighter)`),
		"font size outside --fs-*":     regexp.MustCompile(`font-size:\s*[0-9.]`),
		"root tokens in stylesheet":    regexp.MustCompile(`:root\b`),
	}
	shadowDecl := regexp.MustCompile(`box-shadow:\s*([^;]+);`)
	defined := make(map[string]bool)
	for _, match := range regexp.MustCompile(`(--[a-z0-9-]+):`).FindAllStringSubmatch(readFile(t, filepath.Join(web, "workspace-tokens.css")), -1) {
		defined[match[1]] = true
	}
	usedToken := regexp.MustCompile(`var\((--[a-z0-9-]+)\)`)
	for _, filename := range frontendFiles(t, web, "*.css") {
		base, css := filepath.Base(filename), readFile(t, filename)
		for _, match := range usedToken.FindAllStringSubmatch(css, -1) {
			if !defined[match[1]] {
				t.Errorf("%s uses undefined design token %s", base, match[1])
			}
		}
		if base == "workspace-tokens.css" {
			continue
		}
		for rule, pattern := range banned {
			if found := pattern.FindString(css); found != "" {
				t.Errorf("%s breaks docs/design/DESIGN.md (%s): %q", base, rule, found)
			}
		}
		for _, match := range shadowDecl.FindAllStringSubmatch(css, -1) {
			val := strings.TrimSpace(match[1])
			if val != "none" && !strings.HasPrefix(val, "var(--shadow-") {
				t.Errorf("%s breaks docs/design/DESIGN.md (box-shadow must use --shadow-* token or none): %q", base, val)
			}
		}
	}
	html := readFile(t, filepath.Join(web, "index.html"))
	iconRef := regexp.MustCompile(`href="#(icon-[a-z-]+)"`)
	for _, match := range iconRef.FindAllStringSubmatch(html, -1) {
		if !strings.Contains(html, `<symbol id="`+match[1]+`"`) {
			t.Errorf("index.html references missing icon %s", match[1])
		}
	}
	jsIconRef := regexp.MustCompile(`(?:iconName:\s*|icon\()\s*['"]([a-z-]+)['"]`)
	for _, filename := range frontendFiles(t, web, "*.js") {
		source := readFile(t, filename)
		for _, match := range jsIconRef.FindAllStringSubmatch(source, -1) {
			sym := "icon-" + match[1]
			if !strings.Contains(html, `<symbol id="`+sym+`"`) {
				t.Errorf("%s references missing icon %s", filepath.Base(filename), sym)
			}
		}
	}
	emoji := regexp.MustCompile(`[\x{1F300}-\x{1FAFF}]`)
	for _, pattern := range []string{"*.html", "*.js"} {
		for _, filename := range frontendFiles(t, web, pattern) {
			if found := emoji.FindString(readFile(t, filename)); found != "" {
				t.Errorf("%s uses emoji %q as interface icon", filepath.Base(filename), found)
			}
		}
	}
}

func TestFrontendConfigBoundary(t *testing.T) {
	root := architectureRoot(t)
	source := readFile(t, filepath.Join(root, "frontend", "web", "workspace-template-config.js"))
	for _, forbidden := range []string{"document.", "window.", "get("} {
		if strings.Contains(source, forbidden) {
			t.Errorf("workspace-template-config.js must stay DOM-free, found %q", forbidden)
		}
	}
	uiSource := readFile(t, filepath.Join(root, "frontend", "web", "core-ui.js"))
	for _, forbidden := range []string{"invoke(", "window.mygo"} {
		if strings.Contains(uiSource, forbidden) {
			t.Errorf("core-ui.js must stay backend-agnostic, found %q", forbidden)
		}
	}
}

func TestGoFileLineBudget(t *testing.T) {
	root := architectureRoot(t)
	for _, file := range goFiles(t, filepath.Join(root, "backend", "desktop")) {
		lines := countLines(t, file)
		if lines > architectureFileLineBudget {
			t.Errorf("%s has %d lines, budget is %d; split it before adding more", file, lines, architectureFileLineBudget)
		}
	}
}

func workspaceMethods(t *testing.T, directory string) map[string]bool {
	t.Helper()
	methods := make(map[string]bool)
	for _, filename := range goFiles(t, directory) {
		if strings.HasSuffix(filename, "_test.go") {
			continue
		}
		file, err := parser.ParseFile(token.NewFileSet(), filename, nil, 0)
		if err != nil {
			t.Fatal(err)
		}
		for _, declaration := range file.Decls {
			function, ok := declaration.(*ast.FuncDecl)
			if !ok || function.Recv == nil || len(function.Recv.List) == 0 {
				continue
			}
			receiver := function.Recv.List[0].Type
			if pointer, ok := receiver.(*ast.StarExpr); ok {
				receiver = pointer.X
			}
			if name, ok := receiver.(*ast.Ident); ok && name.Name == "Workspace" {
				methods[function.Name.Name] = true
			}
		}
	}
	return methods
}

func readWorkspaceRoutes(t *testing.T, filename string) map[string]string {
	t.Helper()
	file, err := parser.ParseFile(token.NewFileSet(), filename, nil, 0)
	if err != nil {
		t.Fatal(err)
	}
	routes := make(map[string]string)
	for _, declaration := range file.Decls {
		general, ok := declaration.(*ast.GenDecl)
		if !ok || general.Tok != token.VAR {
			continue
		}
		for _, spec := range general.Specs {
			value, ok := spec.(*ast.ValueSpec)
			if !ok {
				continue
			}
			for index, name := range value.Names {
				if name.Name != "workspaceRoutes" || index >= len(value.Values) {
					continue
				}
				literal, ok := value.Values[index].(*ast.CompositeLit)
				if !ok {
					t.Fatal("workspaceRoutes must be a composite literal")
				}
				for _, element := range literal.Elts {
					pair, ok := element.(*ast.KeyValueExpr)
					if !ok {
						continue
					}
					routes[basicString(t, pair.Key)] = basicString(t, pair.Value)
				}
			}
		}
	}
	return routes
}

func apiRoutePaths(t *testing.T, filename string) map[string]bool {
	t.Helper()
	_, implementation, ok := strings.Cut(readFile(t, filename), "async fn dispatch(")
	if !ok {
		t.Fatal("Rust API dispatch is missing")
	}
	implementation, _, _ = strings.Cut(implementation, "async fn fields(")
	arms := regexp.MustCompile(`(?m)^\s*((?:"[A-Za-z0-9/-]+"(?:\s*\|\s*)?)+)\s*=>`)
	path := regexp.MustCompile(`"([A-Za-z0-9-]+/[A-Za-z0-9/-]+)"`)
	paths := make(map[string]bool)
	for _, arm := range arms.FindAllStringSubmatch(implementation, -1) {
		for _, match := range path.FindAllStringSubmatch(arm[1], -1) {
			paths[match[1]] = true
		}
	}
	if len(paths) == 0 {
		t.Fatal("Rust API has no dispatch cases")
	}
	return paths
}

func frontendFiles(t *testing.T, directory, pattern string) []string {
	t.Helper()
	files, err := filepath.Glob(filepath.Join(directory, pattern))
	if err != nil {
		t.Fatal(err)
	}
	if len(files) == 0 {
		t.Fatalf("no %s files found in %s", pattern, directory)
	}
	return files
}

func frontendInvokeActions(t *testing.T, directory string) map[string]bool {
	t.Helper()
	pattern := regexp.MustCompile(`\binvoke\(\s*['"]([A-Za-z0-9_]+)['"]`)
	actions := make(map[string]bool)
	for _, filename := range frontendFiles(t, directory, "*.js") {
		source := readFile(t, filename)
		for _, match := range pattern.FindAllStringSubmatch(source, -1) {
			actions[match[1]] = true
		}
	}
	return actions
}

func goFiles(t *testing.T, directory string) []string {
	t.Helper()
	var files []string
	err := filepath.WalkDir(directory, func(name string, entry os.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if !entry.IsDir() && strings.HasSuffix(name, ".go") {
			files = append(files, name)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return files
}

func goImports(t *testing.T, filename string) []string {
	t.Helper()
	file, err := parser.ParseFile(token.NewFileSet(), filename, nil, parser.ImportsOnly)
	if err != nil {
		t.Fatal(err)
	}
	var imports []string
	for _, imported := range file.Imports {
		imports = append(imports, strings.Trim(imported.Path.Value, `"`))
	}
	return imports
}

func basicString(t *testing.T, expression ast.Expr) string {
	t.Helper()
	text, ok := stringLiteral(expression)
	if !ok {
		t.Fatalf("expected string literal, got %T", expression)
	}
	return text
}

func stringLiteral(expression ast.Expr) (string, bool) {
	literal, ok := expression.(*ast.BasicLit)
	if !ok || literal.Kind != token.STRING {
		return "", false
	}
	return strings.Trim(literal.Value, "`\""), true
}

func readFile(t *testing.T, filename string) string {
	t.Helper()
	content, err := os.ReadFile(filename)
	if err != nil {
		t.Fatal(err)
	}
	return string(content)
}

func readJSON(t *testing.T, filename string, destination any) {
	t.Helper()
	content, err := os.ReadFile(filename)
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(content, destination); err != nil {
		t.Fatal(err)
	}
}

func countLines(t *testing.T, filename string) int {
	t.Helper()
	file, err := os.Open(filename)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	lines := 0
	for scanner.Scan() {
		lines++
	}
	if err := scanner.Err(); err != nil {
		t.Fatal(err)
	}
	return lines
}
