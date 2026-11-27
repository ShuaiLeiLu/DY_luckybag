package main

import (
	"context"
	"crypto/sha256"
	"embed"
	"encoding/hex"
	"io/fs"
	"log"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"time"

	"github.com/egoist/mygo"
)

//go:embed public/local/index.html public/local/workspace.css public/local/workspace.js
var frontend embed.FS

func localPage(rawURL string) bool {
	destination, err := url.Parse(rawURL)
	if err != nil || destination.User != nil || destination.RawQuery != "" || destination.Fragment != "" {
		return false
	}
	if destination.Path != "/" && destination.Path != "/index.html" {
		return false
	}
	return destination.Scheme == "mygo" && destination.Host == "localhost" ||
		runtime.GOOS == "windows" && destination.Scheme == "http" && destination.Host == "mygo.localhost"
}

func desktopProfileID() string {
	root, err := localBrowserHome()
	if err != nil {
		return ""
	}
	profile := filepath.Clean(root) + "\n" + filepath.Clean(os.TempDir())
	if runtime.GOOS == "windows" {
		profile = strings.ToLower(profile)
	}
	digest := sha256.Sum256([]byte(profile))
	return hex.EncodeToString(digest[:])
}

func main() {
	assets, err := fs.Sub(frontend, "public/local")
	if err != nil {
		log.Fatal(err)
	}
	mygo.App.SetName("QihangLocal")
	if !mygo.App.RequestSingleInstanceLock() {
		return
	}
	mygo.SetFrontend(assets)
	workspace := newWorkspace()
	workspace.desktopProfile = desktopProfileID()
	mygo.Bind(workspace)
	var window *mygo.Window
	mygo.App.WhenReady(func() {
		window = mygo.NewWindow(mygo.WindowOptions{
			Title: "启航 · 本地工作台", Width: 1070, Height: 740, MinWidth: 480, MinHeight: 520,
			AlwaysOnTop: loadWindowPin(),
			Page:        mygo.PageOptions{DevTools: mygo.DevToolsDisabled},
		})
		page := window.Page()
		workspace.setPage(page)
		page.OnWillNavigate(func(event *mygo.NavigateEvent) {
			if !localPage(event.URL) {
				event.PreventDefault()
			}
		})
		page.OnWillDownload(func(event *mygo.DownloadEvent) { event.PreventDefault() })
		page.SetPermissionHandler(func(mygo.PermissionRequest) bool { return false })
		page.SetWindowOpenHandler(func(mygo.WindowOpenRequest) *mygo.WindowOptions { return nil })
		if err := page.LoadURL("mygo://localhost/index.html"); err != nil {
			log.Printf("unable to open local workspace: %v", err)
			mygo.App.Quit()
		}
	})
	mygo.App.OnSecondInstance(func(_ []string, _ string) {
		if window != nil {
			window.Show()
			window.Focus()
		}
	})
	mygo.App.OnWindowAllClosed(mygo.App.Quit)
	runErr := mygo.App.Run()
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	workspace.close(ctx)
	if runErr != nil {
		log.Fatal(runErr)
	}
}
