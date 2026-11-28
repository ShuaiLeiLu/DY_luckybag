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
	if got != "0830fbbafeb7ec7de2882e3e607f21d159b50d6b4936a9b28cb8889b892ff522" {
		t.Fatalf("schema SQL changed: %s", got)
	}
}
