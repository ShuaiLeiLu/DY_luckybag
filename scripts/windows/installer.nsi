; Adapted from the MyGo v0.10.0 installer recipe.
; MIT License
;
; Copyright (c) 2026 MyGo contributors
;
; Permission is hereby granted, free of charge, to any person obtaining a copy
; of this software and associated documentation files (the "Software"), to deal
; in the Software without restriction, including without limitation the rights
; to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
; copies of the Software, and to permit persons to whom the Software is
; furnished to do so, subject to the following conditions:
;
; The above copyright notice and this permission notice shall be included in all
; copies or substantial portions of the Software.
;
; THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
; IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
; FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
; AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
; LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
; OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
; SOFTWARE.

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
Name "${APP_DISPLAY_NAME}"
OutFile "${APP_SETUP}"
InstallDir "$LOCALAPPDATA\Programs\${APP_INSTALL_DIR}"
; An installed app is updated in its folder, the one the user chose or the
; one of a version with another windows.installDirName, as install.ps1 and
; the app's own updates do.
InstallDirRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}" "InstallLocation"
RequestExecutionLevel user
BrandingText " "
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(MYGO_DESKTOP_SHORTCUT)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
!include "MUI2.nsh"
!include "TextFunc.nsh"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
LangString MYGO_DESKTOP_SHORTCUT ${LANG_ENGLISH} "Create a desktop shortcut"

; Quits the app running from the folder on the stack.
!macro CloseApp PREFIX
Function ${PREFIX}CloseApp
  Exch $0
  Push $1
  Push $2
  ; The PowerShell of the system's own architecture, not the 32-bit one
  ; that a 32-bit installer would otherwise start.
  StrCpy $1 "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
  IfFileExists $1 +2
  StrCpy $1 "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
  IfFileExists $1 0 done
  InitPluginsDir
  FileOpen $2 "$PLUGINSDIR\close-app.ps1" w
  FileWrite $2 "$$ErrorActionPreference = 'SilentlyContinue'$\r$\n"
  FileWrite $2 "$$dir = $$env:MYGO_APP_DIR.TrimEnd('\') + '\'$\r$\n"
  FileWrite $2 "# Not the installer, which starts this.$\r$\n"
  FileWrite $2 "$$installer = (Get-CimInstance Win32_Process -Filter $\"ProcessId=$$PID$\").ParentProcessId$\r$\n"
  FileWrite $2 "function Get-AppProcess {$\r$\n"
  FileWrite $2 "$\t@(Get-CimInstance Win32_Process | Where-Object {$\r$\n"
  FileWrite $2 "$\t$\t$$_.ExecutablePath -and $$_.ProcessId -ne $$PID -and $$_.ProcessId -ne $$installer -and $$_.ExecutablePath.StartsWith($$dir, [StringComparison]::OrdinalIgnoreCase)$\r$\n"
  FileWrite $2 "$\t} | ForEach-Object { Get-Process -Id $$_.ProcessId })$\r$\n"
  FileWrite $2 "}$\r$\n"
  FileWrite $2 "$$running = Get-AppProcess$\r$\n"
  FileWrite $2 "if ($$running.Count -eq 0) { exit 0 }$\r$\n"
  FileWrite $2 "if ($$env:MYGO_APP_CHECK -eq '1') { exit 2 }$\r$\n"
  FileWrite $2 "foreach ($$p in $$running) { [void]$$p.CloseMainWindow() }$\r$\n"
  FileWrite $2 "$$deadline = (Get-Date).AddSeconds(10)$\r$\n"
  FileWrite $2 "foreach ($$p in $$running) {$\r$\n"
  FileWrite $2 "$\t$$left = [int]($$deadline - (Get-Date)).TotalMilliseconds$\r$\n"
  FileWrite $2 "$\tif ($$left -lt 0) { $$left = 0 }$\r$\n"
  FileWrite $2 "$\t[void]$$p.WaitForExit($$left)$\r$\n"
  FileWrite $2 "}$\r$\n"
  FileWrite $2 "$$running = @(Get-AppProcess)$\r$\n"
  FileWrite $2 "if ($$running.Count -eq 0) { exit 0 }$\r$\n"
  FileWrite $2 "$$running | Stop-Process -Force$\r$\n"
  FileWrite $2 "$$deadline = (Get-Date).AddSeconds(10)$\r$\n"
  FileWrite $2 "foreach ($$p in $$running) {$\r$\n"
  FileWrite $2 "$\t$$left = [int]($$deadline - (Get-Date)).TotalMilliseconds$\r$\n"
  FileWrite $2 "$\tif ($$left -lt 0) { $$left = 0 }$\r$\n"
  FileWrite $2 "$\t[void]$$p.WaitForExit($$left)$\r$\n"
  FileWrite $2 "}$\r$\n"
  FileWrite $2 "if (@(Get-AppProcess).Count -gt 0) { exit 1 }$\r$\n"
  FileWrite $2 "exit 0$\r$\n"
  FileClose $2
  System::Call 'Kernel32::SetEnvironmentVariable(t "MYGO_APP_SCRIPT", t "$PLUGINSDIR\close-app.ps1")'
  System::Call 'Kernel32::SetEnvironmentVariable(t "MYGO_APP_DIR", t r0)'
  IfSilent close
  System::Call 'Kernel32::SetEnvironmentVariable(t "MYGO_APP_CHECK", t "1")'
  nsExec::Exec '"$1" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "& ([scriptblock]::Create([IO.File]::ReadAllText($$env:MYGO_APP_SCRIPT)))"'
  Pop $2
  System::Call 'Kernel32::SetEnvironmentVariable(t "MYGO_APP_CHECK", t "")'
  StrCmp $2 "2" 0 done
  MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "${APP_DISPLAY_NAME} is running. Close it to continue?" IDOK close
  Abort
  close:
  nsExec::Exec '"$1" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "& ([scriptblock]::Create([IO.File]::ReadAllText($$env:MYGO_APP_SCRIPT)))"'
  Pop $2
  StrCmp $2 "1" 0 done
  MessageBox MB_OK|MB_ICONSTOP "${APP_DISPLAY_NAME} is still running. Quit it, then try again." /SD IDOK
  SetErrorLevel 2
  Quit
  done:
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro CloseApp ""
!insertmacro CloseApp "un."

; Older two-process packages listed their helper in this manifest. Only
; remove that exact owned file, after the replacement desktop is installed.
Function RemoveLegacyService
  IfFileExists "$INSTDIR\zhisuan-service.exe" 0 done
  ClearErrors
  FileOpen $0 "$INSTDIR\.mygo-files" r
  IfErrors done
  read_entry:
    ClearErrors
    FileRead $0 $1
    IfErrors close_manifest
    ${TrimNewLines} $1 $1
    StrCmp $1 "zhisuan-service.exe" remove_service read_entry
  remove_service:
    FileClose $0
    ClearErrors
    Delete "$INSTDIR\zhisuan-service.exe"
    IfErrors 0 done
    Abort "Unable to remove the previous desktop service."
  close_manifest:
    FileClose $0
  done:
    ClearErrors
FunctionEnd

Section
  Push "$INSTDIR"
  Call CloseApp
  SetOutPath "$INSTDIR"
  !ifdef APP_LOADER
    File "WebView2Loader.dll"
  !endif
  File "${APP_EXE}"
  Call RemoveLegacyService
  File ".mygo-files"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  Delete "$SMPROGRAMS\${APP_NAME}.lnk"
  IfFileExists "$DESKTOP\${APP_NAME}.lnk" 0 +3
  Delete "$DESKTOP\${APP_NAME}.lnk"
  Call CreateDesktopShortcut
  CreateShortCut "$SMPROGRAMS\${APP_DISPLAY_NAME}.lnk" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}" "DisplayName" "${APP_DISPLAY_NAME}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}" "NoRepair" 1
SectionEnd

; The finish page offers it, so silent installs (/S) make none.
Function CreateDesktopShortcut
  SetOutPath "$INSTDIR"
  CreateShortCut "$DESKTOP\${APP_DISPLAY_NAME}.lnk" "$INSTDIR\${APP_EXE}"
FunctionEnd

; Deletes the shortcut on the stack, trying again for 5 s while it is in
; use: Explorer opens a new shortcut a few seconds after it appears, not
; sharing it for deletion, and Delete fails meanwhile. It succeeds when
; there is no shortcut.
Function un.DeleteShortcut
  Exch $0
  Push $1
  StrCpy $1 50
  retry:
    ClearErrors
    Delete $0
    IfErrors 0 done
    IntOp $1 $1 - 1
    IntCmp $1 0 done
    Sleep 100
    Goto retry
  done:
  Pop $1
  Pop $0
FunctionEnd

Section "Uninstall"
  Push "$INSTDIR"
  Call un.CloseApp
  Push "$SMPROGRAMS\${APP_DISPLAY_NAME}.lnk"
  Call un.DeleteShortcut
  Push "$DESKTOP\${APP_DISPLAY_NAME}.lnk"
  Call un.DeleteShortcut
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_IDENTIFIER}"
  ; Last, so that the app's folder is gone once the uninstall is done:
  ; the uninstaller runs from a copy of itself that nothing waits for.
  RMDir /r "$INSTDIR"
SectionEnd
