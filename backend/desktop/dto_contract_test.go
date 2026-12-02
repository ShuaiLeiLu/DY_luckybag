package main

import (
	"go/ast"
	"go/parser"
	"go/token"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

type dtoDirection uint8

const (
	dtoExact dtoDirection = iota
	dtoAPISubset
	dtoDesktopSubset
)

func TestBoundaryDTOContract(t *testing.T) {
	root := architectureRoot(t)
	desktopStructs := loadPackageStructs(t, filepath.Join(root, "backend", "desktop"))
	apiStructs := loadPackageStructs(t, filepath.Join(root, "backend", "api"))

	tests := []struct {
		name        string
		desktopType string
		apiType     string
		mode        dtoDirection
	}{
		{name: "activity timing range", desktopType: "activityTimingRange", apiType: "activityTimingRange", mode: dtoExact},
		{name: "live account observation", desktopType: "liveAccountObservationResult", apiType: "liveAccountObservationResult", mode: dtoExact},
		{name: "response envelope", desktopType: "apiResponse", apiType: "response", mode: dtoAPISubset},
		{name: "live task account", desktopType: "liveTaskAccount", apiType: "liveTaskAccount", mode: dtoExact},
		{name: "task room assignment", desktopType: "taskRoomAssignment", apiType: "assignedTaskRoom", mode: dtoExact},
		{name: "task room", desktopType: "taskRoom", apiType: "collectedMatchRoom", mode: dtoDesktopSubset},
		{name: "scheduled browser task", desktopType: "scheduledBrowserTask", apiType: "liveScheduleDispatchTask", mode: dtoExact},
		{name: "collection room ids", desktopType: "collectionRoomIDs", apiType: "collectedBagRoomIDs", mode: dtoExact},
		{name: "browser catalog sync window", desktopType: "syncBrowserCatalogWindow", apiType: "syncBrowserCatalogWindow", mode: dtoExact},
		{name: "browser catalog sync group", desktopType: "syncBrowserCatalogGroup", apiType: "syncBrowserCatalogGroup", mode: dtoExact},
		{name: "live lottery task state", desktopType: "liveLotteryTaskState", apiType: "liveLotteryTask", mode: dtoDesktopSubset},
		{name: "live lottery prize", desktopType: "lotteryBrowserPrize", apiType: "liveLotteryPrize", mode: dtoExact},
	}

	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			desktop := resolveStructJSONFields(t, desktopStructs, test.desktopType, make(map[string]bool))
			api := resolveStructJSONFields(t, apiStructs, test.apiType, make(map[string]bool))
			if test.mode != dtoDesktopSubset {
				for jsonName := range api {
					if _, ok := desktop[jsonName]; !ok {
						t.Errorf("desktop %s is missing API JSON field %q", test.desktopType, jsonName)
					}
				}
			}
			if test.mode != dtoAPISubset {
				for jsonName := range desktop {
					if _, ok := api[jsonName]; !ok {
						t.Errorf("API %s is missing desktop JSON field %q", test.apiType, jsonName)
					}
				}
			}
		})
	}
}

func loadPackageStructs(t *testing.T, directory string) map[string]*ast.StructType {
	t.Helper()
	structs := make(map[string]*ast.StructType)
	for _, filename := range goFiles(t, directory) {
		if strings.HasSuffix(filename, "_test.go") {
			continue
		}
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
				if !ok {
					continue
				}
				if structure, ok := definition.Type.(*ast.StructType); ok {
					structs[definition.Name.Name] = structure
				}
			}
		}
	}
	return structs
}

func resolveStructJSONFields(t *testing.T, structs map[string]*ast.StructType, typeName string, seen map[string]bool) map[string]string {
	t.Helper()
	structure, ok := structs[typeName]
	if !ok {
		t.Fatalf("struct type %s not found in package", typeName)
	}
	if seen[typeName] {
		return nil
	}
	seen[typeName] = true
	fields := make(map[string]string)
	for _, field := range structure.Fields.List {
		if len(field.Names) == 0 {
			embedded := field.Type
			if pointer, ok := embedded.(*ast.StarExpr); ok {
				embedded = pointer.X
			}
			if ident, ok := embedded.(*ast.Ident); ok {
				for jsonName, goName := range resolveStructJSONFields(t, structs, ident.Name, seen) {
					if _, exists := fields[jsonName]; !exists {
						fields[jsonName] = goName
					}
				}
			}
			continue
		}
		for _, name := range field.Names {
			if !ast.IsExported(name.Name) {
				continue
			}
			jsonName := name.Name
			if field.Tag != nil {
				tag := reflect.StructTag(strings.Trim(field.Tag.Value, "`")).Get("json")
				if tag == "-" {
					continue
				}
				if prefix := strings.Split(tag, ",")[0]; prefix != "" {
					jsonName = prefix
				}
			}
			fields[jsonName] = name.Name
		}
	}
	return fields
}
