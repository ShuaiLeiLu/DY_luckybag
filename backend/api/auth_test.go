package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"golang.org/x/crypto/bcrypt"
)

func TestChangePasswordRejectsInvalidPayloadBeforeDatabaseAccess(t *testing.T) {
	tests := []struct {
		name  string
		body  string
		error string
	}{
		{name: "missing old password", body: `{"newPassword":"12345678"}`, error: "旧密码不能为空"},
		{name: "short new password", body: `{"oldPassword":"12345678","newPassword":"short"}`, error: "新密码须为 6–20 个字符"},
		{name: "long new password", body: `{"oldPassword":"12345678","newPassword":"` + strings.Repeat("x", 73) + `"}`, error: "新密码须为 6–20 个字符"},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			var values map[string]any
			if err := json.Unmarshal([]byte(test.body), &values); err != nil {
				t.Fatal(err)
			}
			request := httptest.NewRequest(http.MethodPost, "/api/user/changePassword", nil)
			request = request.WithContext(context.WithValue(request.Context(), bodyKey{}, values))
			recorder := httptest.NewRecorder()
			(&server{}).changePassword(recorder, request)
			var result response
			if err := json.Unmarshal(recorder.Body.Bytes(), &result); err != nil {
				t.Fatal(err)
			}
			if result.Code != 400 || !strings.Contains(result.Message, test.error) {
				t.Fatalf("response = %+v", result)
			}
		})
	}
}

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
