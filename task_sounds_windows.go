package main

import "golang.org/x/sys/windows"

var messageBeep = windows.NewLazySystemDLL("user32.dll").NewProc("MessageBeep")

func playTaskChime(setting string) {
	const iconInformation = 0x40
	const iconWarning = 0x30
	sound := uintptr(iconInformation)
	if setting == errorTaskSound {
		sound = iconWarning
	}
	_, _, _ = messageBeep.Call(sound)
}
