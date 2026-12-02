package main

import (
	"errors"
	"os"
	"path/filepath"
)

func windowPinPath() (string, error) {
	dir, err := os.UserConfigDir()
	if err != nil {
		return "", err
	}
	return filepath.Join(dir, "ZhisuanLocal", "window-topmost"), nil
}

func loadWindowPin() bool {
	path, err := windowPinPath()
	if err != nil {
		return false
	}
	info, err := os.Lstat(path)
	return err == nil && info.Mode().IsRegular()
}

func saveWindowPin(enabled bool) error {
	path, err := windowPinPath()
	if err != nil {
		return err
	}
	info, err := os.Lstat(path)
	switch {
	case err == nil && !info.Mode().IsRegular():
		return errors.New("window pin preference is not a regular file")
	case err == nil && enabled:
		return nil
	case err == nil:
		return os.Remove(path)
	case !errors.Is(err, os.ErrNotExist):
		return err
	case !enabled:
		return nil
	}
	if err := os.MkdirAll(filepath.Dir(path), 0700); err != nil {
		return err
	}
	file, err := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0600)
	if err != nil {
		return err
	}
	return file.Close()
}
