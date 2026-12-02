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
	if got != "79146cf9a602e2a5b0d00fc26919b17aa964f7e8baca026ec2260e5e5109fe29" {
		t.Fatalf("schema SQL changed: %s", got)
	}
}
