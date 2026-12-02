package main

import (
	"encoding/base64"
	"unsafe"

	"golang.org/x/sys/windows"
)

func protectRememberedPassword(user, password string) (string, error) {
	plain := []byte(password)
	defer clear(plain)
	protected, err := rememberedPasswordDPAPI(user, plain, false)
	if err != nil {
		return "", err
	}
	return base64.RawStdEncoding.EncodeToString(protected), nil
}

func unprotectRememberedPassword(user, protected string) (string, error) {
	ciphertext, err := base64.RawStdEncoding.DecodeString(protected)
	if err != nil || len(ciphertext) == 0 {
		return "", errRememberedPassword
	}
	plain, err := rememberedPasswordDPAPI(user, ciphertext, true)
	defer clear(plain)
	if err != nil || len(plain) == 0 || len(plain) > 72 {
		return "", errRememberedPassword
	}
	return string(plain), nil
}

func rememberedPasswordDPAPI(user string, input []byte, decrypt bool) ([]byte, error) {
	if len(input) == 0 || len(input) > 4096 {
		return nil, errRememberedPassword
	}
	scope := []byte("ZhisuanLocal remembered login\x00" + user)
	data := windows.DataBlob{Size: uint32(len(input)), Data: &input[0]}
	entropy := windows.DataBlob{Size: uint32(len(scope)), Data: &scope[0]}
	var output windows.DataBlob
	var err error
	if decrypt {
		err = windows.CryptUnprotectData(&data, nil, &entropy, 0, nil, windows.CRYPTPROTECT_UI_FORBIDDEN, &output)
	} else {
		err = windows.CryptProtectData(&data, nil, &entropy, 0, nil, windows.CRYPTPROTECT_UI_FORBIDDEN, &output)
	}
	if output.Data != nil {
		defer windows.LocalFree(windows.Handle(unsafe.Pointer(output.Data)))
	}
	if err != nil || output.Data == nil || output.Size == 0 || output.Size > 4096 {
		return nil, errRememberedPassword
	}
	bytes := unsafe.Slice(output.Data, int(output.Size))
	if decrypt {
		defer clear(bytes)
	}
	return append([]byte(nil), bytes...), nil
}
