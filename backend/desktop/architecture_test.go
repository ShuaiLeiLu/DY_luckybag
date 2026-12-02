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
	"reflect"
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
		"backend/api",
		"mygo.json",
		"docker-compose.yml",
	} {
		if _, err := os.Stat(filepath.Join(root, filepath.FromSlash(name))); err != nil {
			t.Errorf("required architecture path %s: %v", name, err)
		}
	}
	for _, name := range []string{"public", "server"} {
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
	if !strings.Contains(compose, "context: ./backend/api") {
		t.Error("docker-compose.yml must build the API from ./backend/api")
	}
}

func TestArchitectureImports(t *testing.T) {
	root := architectureRoot(t)
	for _, file := range goFiles(t, filepath.Join(root, "backend", "api")) {
		for _, imported := range goImports(t, file) {
			if strings.HasPrefix(imported, "zhisuan.local/desktop") {
				t.Errorf("%s imports desktop module %s", file, imported)
			}
		}
	}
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

	apiPaths := apiRoutePaths(t, filepath.Join(root, "backend", "api", "router.go"))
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
		"browser/removeAccount":                "API retains legacy window removal route for fixtures",
		"browser/removeGroup":                  "API retains legacy group removal route for fixtures",
		"browser/saveAccount":                  "API retains legacy window creation route for fixtures",
		"browser/saveGroup":                    "API retains legacy group creation route for fixtures",
		"database/jsondb/delete":               "API retains jsondb delete route for fixtures",
		"history/import":                       "API retains history import route for backend migration",
		"history/importSQLite":                 "desktop imports a local SQLite backup",
		"manager/assignRoom":                   "desktop workers assign rooms directly",
		"manager/listTestTaskSyncTargets":      "API retains local test task sync targets",
		"manager/liveAccountObserved":          "desktop reports account observations",
		"manager/liveLotteryRunStatus":         "desktop polls live task status",
		"manager/liveLotteryStatus":            "desktop polls a live task",
		"manager/liveLotteryUpdate":            "desktop advances a live task",
		"manager/startLiveLotteryBatch":        "desktop starts a live batch",
		"manager/startTask":                    "API retains local bag task start route",
		"manager/stopLiveLotteryBatch":         "desktop stops a live batch",
		"manager/stopLiveLotteryWindows":       "desktop removes task windows",
		"manager/stopSelectedLiveLotteryTasks": "desktop stops selected live tasks",
		"manager/stopTask":                     "API retains local bag task stop route",
		"manager/syncTestTaskTemplate":         "API retains local bag task sync route",
		"manager/testTaskStatus":               "API retains local bag task status route",
		"notifications/feishu/test":            "API retains Feishu webhook test endpoint",
		"notifications/sounds/get":             "desktop reads sound settings for alert playback",
		"notifications/sounds/set":             "API retains sound settings write route for compatibility",
		"reports/runs":                         "API retains daily report runs endpoint",
		"reports/schedule/get":                 "API retains daily report schedule read endpoint",
		"reports/schedule/save":                "API retains daily report schedule save endpoint",
		"taskSchedules/importLegacy":           "desktop imports legacy schedules",
		"taskSchedules/liveDispatch":           "desktop claims scheduled live tasks",
		"templates/archive":                    "desktop exports a template archive",
		"templates/import":                     "desktop imports a template archive",
		"templates/inspectBagRound":            "API retains bag round inspector endpoint",
		"templates/previewBagPlan":             "API retains bag plan preview endpoint",
		"user/logout":                          "desktop closes session on exit",
		"v2/addLiveRoom":                       "desktop uploads collected rooms",
		"v2/checkLiveRoom":                     "desktop checks collected rooms",
		"v2/client-config":                     "desktop refreshes online-count config",
		"v2/live-room/match":                   "desktop matches collected rooms",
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
	totalCalls := 0
	for _, filename := range frontendFiles(t, filepath.Join(root, "frontend", "web"), "*.js") {
		base := filepath.Base(filename)
		source := readFile(t, filename)
		if dynamicPattern.MatchString(source) {
			t.Errorf("%s uses dynamic Workspace.${...} RPC dispatch; use explicit string literals", base)
		}
		for _, match := range callPattern.FindAllStringSubmatch(source, -1) {
			totalCalls++
			if match[1] == "Request" && base != "workspace.js" {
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
	wantBefore := []string{"workspace-template-config.js", "workspace-template-fields.js"}
	wantAfter := []string{
		"workspace-account-workspace.js",
		"workspace-backpack.js",
		"workspace-collection.js",
		"workspace-settings.js",
		"workspace-ck.js",
		"workspace-window-arrangement.js",
		"workspace-reports.js",
		"workspace-schedules.js",
	}
	workspace, ok := order["workspace.js"]
	if !ok {
		t.Fatal("index.html does not load workspace.js")
	}
	for _, name := range wantBefore {
		pos, ok := order[name]
		if !ok {
			t.Errorf("index.html does not load %s", name)
		} else if pos >= workspace {
			t.Errorf("%s must load before workspace.js", name)
		}
	}
	for _, name := range wantAfter {
		pos, ok := order[name]
		if !ok {
			t.Errorf("index.html does not load %s", name)
		} else if pos <= workspace {
			t.Errorf("%s must load after workspace.js", name)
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
	if len(ids) == 0 {
		t.Fatal("index.html has no element ids")
	}
	getPattern := regexp.MustCompile(`\bget\(\s*['"]([A-Za-z0-9_-]+)['"]\s*\)`)
	for _, filename := range frontendFiles(t, filepath.Join(root, "frontend", "web"), "*.js") {
		base := filepath.Base(filename)
		source := readFile(t, filename)
		for _, match := range getPattern.FindAllStringSubmatch(source, -1) {
			if !ids[match[1]] {
				t.Errorf("%s calls get(%q) but id=%q does not exist in index.html", base, match[1], match[1])
			}
		}
	}
}

func TestFrontendFileBudget(t *testing.T) {
	root := architectureRoot(t)
	limits := map[string]int{
		"frontend/web/workspace.js":                 2200,
		"frontend/web/workspace.css":                2450,
		"frontend/web/workspace-reports.js":         560,
		"frontend/web/workspace-schedules.js":       380,
		"frontend/web/workspace-settings.js":        440,
		"frontend/web/workspace-collection.js":      220,
		"frontend/web/workspace-template-config.js": 260,
		"frontend/web/workspace-tokens.css":         100,
	}
	for name := range limits {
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
			limit, ok := limits[relative]
			if !ok {
				limit = 800
			}
			if lines := countLines(t, filename); lines > limit {
				t.Errorf("%s has %d lines, budget %d", relative, lines, limit)
			}
		}
	}
}

func TestFrontendStyleOrder(t *testing.T) {
	root := architectureRoot(t)
	source := readFile(t, filepath.Join(root, "frontend", "web", "index.html"))
	matches := regexp.MustCompile(`<link[^>]+href="\./([^"]+\.css)"`).FindAllStringSubmatch(source, -1)
	order := make(map[string]int)
	for index, match := range matches {
		order[match[1]] = index
	}
	tokens, ok := order["workspace-tokens.css"]
	if !ok {
		t.Fatal("index.html does not load workspace-tokens.css")
	}
	workspace, ok := order["workspace.css"]
	if !ok {
		t.Fatal("index.html does not load workspace.css")
	}
	if tokens >= workspace {
		t.Error("workspace-tokens.css must load before workspace.css")
	}
	workspaceSource := readFile(t, filepath.Join(root, "frontend", "web", "workspace.css"))
	if regexp.MustCompile(`(?m)^:root\s*\{`).MatchString(workspaceSource) {
		t.Error("design tokens must stay in workspace-tokens.css")
	}
	tokenSource := readFile(t, filepath.Join(root, "frontend", "web", "workspace-tokens.css"))
	if !strings.Contains(tokenSource, "--accent:") {
		t.Error("workspace-tokens.css is missing the accent token")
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
}

func TestBoundaryDTOContract(t *testing.T) {
	root := architectureRoot(t)
	tests := []struct {
		name        string
		desktopType string
		desktopFile string
		apiType     string
		apiFile     string
		apiSubset   bool
	}{
		{
			name:        "activity timing range",
			desktopType: "activityTimingRange",
			desktopFile: "backend/desktop/browser_accounts.go",
			apiType:     "activityTimingRange",
			apiFile:     "backend/api/room_assignment.go",
		},
		{
			name:        "live account observation",
			desktopType: "liveAccountObservationResult",
			desktopFile: "backend/desktop/live_account_session.go",
			apiType:     "liveAccountObservationResult",
			apiFile:     "backend/api/live_account_observation.go",
		},
		{
			name:        "response envelope",
			desktopType: "apiResponse",
			desktopFile: "backend/desktop/workspace.go",
			apiType:     "response",
			apiFile:     "backend/api/main.go",
			apiSubset:   true,
		},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			desktop := structJSONFields(t, filepath.Join(root, filepath.FromSlash(test.desktopFile)), test.desktopType)
			api := structJSONFields(t, filepath.Join(root, filepath.FromSlash(test.apiFile)), test.apiType)
			for jsonName := range api {
				if _, ok := desktop[jsonName]; !ok {
					t.Errorf("desktop %s is missing API field %q", test.desktopType, jsonName)
				}
			}
			if test.apiSubset {
				return
			}
			for jsonName := range desktop {
				if _, ok := api[jsonName]; !ok {
					t.Errorf("API %s is missing desktop field %q", test.apiType, jsonName)
				}
			}
		})
	}
}

func TestGoFileLineBudget(t *testing.T) {
	root := architectureRoot(t)
	for _, directory := range []string{"backend/desktop", "backend/api"} {
		for _, file := range goFiles(t, filepath.Join(root, filepath.FromSlash(directory))) {
			lines := countLines(t, file)
			if lines > architectureFileLineBudget {
				t.Errorf("%s has %d lines, budget is %d; split it before adding more", file, lines, architectureFileLineBudget)
			}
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

func structJSONFields(t *testing.T, filename, typeName string) map[string]string {
	t.Helper()
	file, err := parser.ParseFile(token.NewFileSet(), filename, nil, 0)
	if err != nil {
		t.Fatal(err)
	}
	for _, declaration := range file.Decls {
		general, ok := declaration.(*ast.GenDecl)
		if !ok || general.Tok != token.TYPE {
			continue
		}
		for _, spec := range general.Specs {
			definition, ok := spec.(*ast.TypeSpec)
			if !ok || definition.Name.Name != typeName {
				continue
			}
			structure, ok := definition.Type.(*ast.StructType)
			if !ok {
				t.Fatalf("%s in %s is not a struct", typeName, filename)
			}
			fields := make(map[string]string)
			for _, field := range structure.Fields.List {
				if len(field.Names) == 0 {
					continue
				}
				jsonName := field.Names[0].Name
				if field.Tag != nil {
					tag := reflect.StructTag(strings.Trim(field.Tag.Value, "`")).Get("json")
					if name := strings.Split(tag, ",")[0]; name != "" {
						jsonName = name
					}
				}
				fields[jsonName] = field.Names[0].Name
			}
			return fields
		}
	}
	t.Fatalf("type %s not found in %s", typeName, filename)
	return nil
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
	file, err := parser.ParseFile(token.NewFileSet(), filename, nil, 0)
	if err != nil {
		t.Fatal(err)
	}
	paths := make(map[string]bool)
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
				if name.Name != "apiRoutes" || index >= len(value.Values) {
					continue
				}
				literal, ok := value.Values[index].(*ast.CompositeLit)
				if !ok {
					t.Fatal("apiRoutes must be a composite literal")
				}
				for _, element := range literal.Elts {
					pair, ok := element.(*ast.KeyValueExpr)
					if !ok {
						continue
					}
					paths[basicString(t, pair.Key)] = true
				}
			}
		}
	}
	if len(paths) == 0 {
		t.Fatal("apiRoutes is empty")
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
