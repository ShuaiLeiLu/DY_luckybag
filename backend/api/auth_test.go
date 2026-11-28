package main

import (
	"crypto/sha256"
	"encoding/hex"
	"testing"

	"golang.org/x/crypto/bcrypt"
)

func TestVerifyPasswordSupportsBcryptAndLegacySHA256(t *testing.T) {
	digest, err := bcrypt.GenerateFromPassword([]byte("current password"), bcrypt.MinCost)
	if err != nil {
		t.Fatal(err)
	}
	if !verifyPassword("current password", string(digest), "") {
		t.Error("bcrypt password must verify")
	}
	if verifyPassword("wrong password", string(digest), "") {
		t.Error("wrong bcrypt password must not verify")
	}
	if verifyPassword("current password", string(digest), "legacy-salt") {
		t.Error("bcrypt digest must not verify through the legacy salt path")
	}

	const salt = "legacy-salt"
	sum := sha256.Sum256([]byte(salt + "\x00" + "old password"))
	legacy := hex.EncodeToString(sum[:])
	if !verifyPassword("old password", legacy, salt) {
		t.Error("legacy SHA-256 password must verify")
	}
	if verifyPassword("wrong password", legacy, salt) {
		t.Error("wrong legacy SHA-256 password must not verify")
	}
	if verifyPassword("old password", legacy, "") {
		t.Error("legacy digest must not verify through the bcrypt path")
	}
}
