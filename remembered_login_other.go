//go:build !windows

package main

func protectRememberedPassword(string, string) (string, error) {
	return "", errRememberedPassword
}

func unprotectRememberedPassword(string, string) (string, error) {
	return "", errRememberedPassword
}
