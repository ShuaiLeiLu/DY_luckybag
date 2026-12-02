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

	for _, action := range frontendInvokeActions(t, filepath.Join(root, "frontend", "web", "workspace.js")) {
		if _, ok := routes[action]; !ok {
			t.Errorf("frontend invoke(%q) has no workspaceRoutes entry", action)
		}
	}

	apiSource := readFile(t, filepath.Join(root, "backend", "api", "main.go"))
	apiPaths := apiRoutePaths(t, filepath.Join(root, "backend", "api", "router.go"))
	for action, route := range routes {
		switch {
		case route == "/health":
			if !strings.Contains(apiSource, `HandleFunc("/health"`) {
				t.Errorf("workspaceRoutes[%q] uses /health but API has no health handler", action)
			}
		case strings.HasPrefix(route, "/api/"):
			apiPath := strings.TrimPrefix(route, "/api/")
			workspaceAPIPaths[apiPath] = true
			if !apiPaths[apiPath] {
				t.Errorf("workspaceRoutes[%q] = %s has no API dispatch case %q", action, route, apiPath)
			}
		default:
			t.Errorf("workspaceRoutes[%q] = %q is not an API path", action, route)
		}
	}

	desktopOnly := map[string]string{
		"browser/openAccountBrowser":           "desktop opens the bound browser profile",
		"browser/updateWallet":                 "desktop persists queried wallet diamonds",
		"browser/syncCatalog":                  "desktop syncs BitBrowser groups and windows",
		"browser/removeAccount":                "API retains legacy window removal route for fixtures",
		"browser/removeGroup":                  "API retains legacy group removal route for fixtures",
		"browser/saveAccount":                  "API retains legacy window creation route for fixtures",
		"browser/saveGroup":                    "API retains legacy group creation route for fixtures",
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
	frontend := readFile(t, filepath.Join(root, "frontend", "web", "workspace.js"))
	matches := regexp.MustCompile(`window\.mygo\.call\(\s*['"]Workspace\.([A-Za-z0-9_]+)['"]`).FindAllStringSubmatch(frontend, -1)
	if len(matches) == 0 {
		t.Fatal("workspace.js has no Workspace bindings")
	}
	methods := workspaceMethods(t, filepath.Join(root, "backend", "desktop"))
	for _, match := range matches {
		if !methods[match[1]] {
			t.Errorf("frontend calls Workspace.%s but no such method exists", match[1])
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
	order := make(map[string]int)
	for index, match := range matches {
		order[match[1]] = index
	}
	config, ok := order["workspace-template-config.js"]
	if !ok {
		t.Fatal("index.html does not load workspace-template-config.js")
	}
	workspace, ok := order["workspace.js"]
	if !ok {
		t.Fatal("index.html does not load workspace.js")
	}
	if config >= workspace {
		t.Error("workspace-template-config.js must load before workspace.js")
	}
	collection, ok := order["workspace-collection.js"]
	if !ok {
		t.Fatal("index.html does not load workspace-collection.js")
	}
	if collection <= workspace {
		t.Error("workspace-collection.js must load after workspace.js")
	}
	settings, ok := order["workspace-settings.js"]
	if !ok {
		t.Fatal("index.html does not load workspace-settings.js")
	}
	if settings <= workspace {
		t.Error("workspace-settings.js must load after workspace.js")
	}
	reports, ok := order["workspace-reports.js"]
	if !ok {
		t.Fatal("index.html does not load workspace-reports.js")
	}
	if reports <= workspace {
		t.Error("workspace-reports.js must load after workspace.js")
	}
	schedules, ok := order["workspace-schedules.js"]
	if !ok {
		t.Fatal("index.html does not load workspace-schedules.js")
	}
	if schedules <= workspace {
		t.Error("workspace-schedules.js must load after workspace.js")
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

func frontendInvokeActions(t *testing.T, filename string) []string {
	t.Helper()
	source := readFile(t, filename)
	matches := regexp.MustCompile(`invoke\(\s*['"]([A-Za-z0-9_]+)['"]`).FindAllStringSubmatch(source, -1)
	seen := make(map[string]bool)
	var actions []string
	for _, match := range matches {
		if !seen[match[1]] {
			seen[match[1]] = true
			actions = append(actions, match[1])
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
