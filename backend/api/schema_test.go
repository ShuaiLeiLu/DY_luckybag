package main

import (
	"crypto/sha256"
	"encoding/hex"
	"testing"
)

func TestSchemaSQLStable(t *testing.T) {
	sum := sha256.Sum256([]byte(schemaSQL))
	got := hex.EncodeToString(sum[:])
	t.Logf("schema sha256: %s", got)
	if got != "2ab16250ccef4f669a7f4af178f92a2d62b54bfeaa11d7bd50c20184daa9d231" {
		t.Fatalf("schema SQL changed: %s", got)
	}
}
