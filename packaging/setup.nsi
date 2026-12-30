Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!ifndef LITERUST_VERSION
  !error "Pass /DLITERUST_VERSION=<Cargo package version> from the release metadata."
!endif
Name "LiteRust"
OutFile "LiteRust-${LITERUST_VERSION}-Setup-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\LiteRust"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "literust.ico"
UninstallIcon "literust.ico"
InstallDirRegKey HKCU "Software\LiteRust" "InstallDir"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\literust-browser.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"
Function .onInit
${IfNot} ${RunningX64}
MessageBox MB_ICONSTOP "Требуется Windows x64."
Abort
${EndIf}
SetShellVarContext current
FunctionEnd
!macro CloseLiteRust ACTION
InitPluginsDir
SetOutPath "$PLUGINSDIR"
File "close-browser.exe"
nsExec::ExecToStack '"$PLUGINSDIR\close-browser.exe" "$INSTDIR" "$LOCALAPPDATA\LiteRustBrowser\diagnostics\${ACTION}-close.log"'
Pop $0
Pop $1
CreateDirectory "$LOCALAPPDATA\LiteRustBrowser\diagnostics"
FileOpen $4 "$LOCALAPPDATA\LiteRustBrowser\diagnostics\${ACTION}-helper.log" w
FileWrite $4 "$0$\r$\n$1"
FileClose $4
${If} $0 != 0
MessageBox MB_ICONSTOP "Закройте LiteRust и повторите операцию. Открытый браузер не был завершён принудительно." /SD IDOK
SetErrorLevel 1
Abort
${EndIf}
!macroend
!macro BrowserAndLoader
File "..\target\release\literust-browser.exe"
File "WebView2Loader.dll"
!macroend
Section "LiteRust"
; Probe from temporary storage. A failed runtime repair must not replace the
; previous browser, alter its registration, or interrupt its running windows.
InitPluginsDir
SetOutPath "$PLUGINSDIR"
!insertmacro BrowserAndLoader
ClearErrors
ExecWait '"$PLUGINSDIR\literust-browser.exe" --check-runtime' $2
IfErrors probe_launch_failed
StrCmp $2 0 runtime_ready
File /oname=WebView2Setup.exe "..\runtime-installer.exe"
ClearErrors
ExecWait '"$PLUGINSDIR\WebView2Setup.exe" /silent /install' $0
IfErrors runtime_launch_failed
ClearErrors
ExecWait '"$PLUGINSDIR\literust-browser.exe" --check-runtime' $2
IfErrors probe_launch_failed
StrCmp $2 0 runtime_ready
MessageBox MB_ICONSTOP "WebView2 не установлен. Код установки среды: $0. Код проверки: $2." /SD IDOK
Goto preflight_failed
runtime_launch_failed:
MessageBox MB_ICONSTOP "Не удалось запустить установщик WebView2." /SD IDOK
Goto preflight_failed
probe_launch_failed:
MessageBox MB_ICONSTOP "Не удалось запустить проверку WebView2." /SD IDOK
preflight_failed:
SetErrorLevel 1
Abort
runtime_ready:
!insertmacro CloseLiteRust install
SetOutPath "$INSTDIR"
!insertmacro BrowserAndLoader
; Verify the pinned payload even for a manual makensis invocation.
!system 'python -B "../tools/fetch-xray.py" --output "../target/release/xray.exe"' = 0
File "..\target\release\xray.exe"
File "..\vendor\sing-box\sing-box.exe"
File "..\vendor\sing-box\libcronet.dll"
File /oname=SINGBOX-LICENSE.txt "..\vendor\sing-box\LICENSE"
File /oname=SINGBOX-SOURCE.txt "..\vendor\sing-box\SOURCE.txt"
File /oname=SINGBOX-COPYING.txt "..\vendor\sing-box\COPYING"
File "system-vpn.ps1"
File /oname=XRAY-LICENSE.txt "..\vendor\xray\LICENSE"
File /oname=XRAY-SOURCE.txt "..\vendor\xray\SOURCE.txt"
File "literust.ico"
StrCpy $3 "$INSTDIR\literust.ico"
IfFileExists "$LOCALAPPDATA\LiteRustBrowser\custom.ico" 0 +2
StrCpy $3 "$LOCALAPPDATA\LiteRustBrowser\custom.ico"
CreateDirectory "$SMPROGRAMS\LiteRust"
CreateShortcut "$SMPROGRAMS\LiteRust\LiteRust.lnk" "$INSTDIR\literust-browser.exe" "" "$3"
CreateShortcut "$DESKTOP\LiteRust.lnk" "$INSTDIR\literust-browser.exe" "" "$3"
WriteRegStr HKCU "Software\Classes\LiteRust.URL" "" "LiteRust URL"
WriteRegStr HKCU "Software\Classes\LiteRust.URL" "URL Protocol" ""
WriteRegStr HKCU "Software\Classes\LiteRust.URL\shell\open\command" "" '"$INSTDIR\literust-browser.exe" --open-url "%1"'
WriteRegStr HKCU "Software\LiteRust\Capabilities" "ApplicationName" "LiteRust"
WriteRegStr HKCU "Software\LiteRust\Capabilities" "ApplicationDescription" "LiteRust web browser"
WriteRegStr HKCU "Software\LiteRust\Capabilities\URLAssociations" "http" "LiteRust.URL"
WriteRegStr HKCU "Software\LiteRust\Capabilities\URLAssociations" "https" "LiteRust.URL"
WriteRegStr HKCU "Software\RegisteredApplications" "LiteRust" "Software\LiteRust\Capabilities"
WriteUninstaller "$INSTDIR\Uninstall.exe"
WriteRegStr HKCU "Software\LiteRust" "InstallDir" "$INSTDIR"
WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteRust" "DisplayVersion" "${LITERUST_VERSION}"
WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteRust" "DisplayName" "LiteRust"
WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteRust" "UninstallString" '"$INSTDIR\Uninstall.exe"'
WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteRust" "DisplayIcon" "$INSTDIR\literust-browser.exe"
SectionEnd
; Only uninstall named application files. A locked payload must leave the
; uninstaller and registration in place so the same operation can be retried.
!macro DeletePayload NAME
Delete "$INSTDIR\${NAME}"
IfFileExists "$INSTDIR\${NAME}" uninstall_busy
!macroend
Section "Uninstall"
SetShellVarContext current
!insertmacro CloseLiteRust uninstall
!insertmacro DeletePayload "literust.ico"
!insertmacro DeletePayload "literust-browser.exe"
!insertmacro DeletePayload "WebView2Loader.dll"
!insertmacro DeletePayload "xray.exe"
!insertmacro DeletePayload "sing-box.exe"
!insertmacro DeletePayload "libcronet.dll"
!insertmacro DeletePayload "system-vpn.ps1"
!insertmacro DeletePayload "system-vpn.ps1.launcher.log"
!insertmacro DeletePayload "system-vpn.ps1.wrapper.log"
!insertmacro DeletePayload "system-vpn.ps1.fatal.log"
!insertmacro DeletePayload "system-vpn.ps1.stderr.log"
!insertmacro DeletePayload "tun-helper-error.log"
!insertmacro DeletePayload "SINGBOX-LICENSE.txt"
!insertmacro DeletePayload "SINGBOX-SOURCE.txt"
!insertmacro DeletePayload "SINGBOX-COPYING.txt"
!insertmacro DeletePayload "XRAY-LICENSE.txt"
!insertmacro DeletePayload "XRAY-SOURCE.txt"
; Another copy may now own the per-user registration and both shortcuts.
ReadRegStr $0 HKCU "Software\LiteRust" "InstallDir"
StrCmp $0 "" uninstall_local
ClearErrors
GetFullPathName $0 "$0"
IfErrors uninstall_local
GetFullPathName $1 "$INSTDIR"
IfErrors uninstall_local
StrCmp $0 $1 0 uninstall_local
Delete "$DESKTOP\LiteRust.lnk"
Delete "$SMPROGRAMS\LiteRust\LiteRust.lnk"
RMDir "$SMPROGRAMS\LiteRust"
DeleteRegValue HKCU "Software\RegisteredApplications" "LiteRust"
DeleteRegKey HKCU "Software\LiteRust\Capabilities"
DeleteRegKey HKCU "Software\Classes\LiteRust.URL"
DeleteRegValue HKCU "Software\LiteRust" "InstallDir"
DeleteRegKey /ifempty HKCU "Software\LiteRust"
DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteRust"
uninstall_local:
Delete "$INSTDIR\Uninstall.exe"
RMDir "$INSTDIR"
; Browser profile and unrecognized files are intentionally preserved.
Goto uninstall_done
uninstall_busy:
MessageBox MB_ICONSTOP "Не удалось удалить файл LiteRust. Закройте использующую его программу и повторите удаление." /SD IDOK
SetErrorLevel 1
Abort
uninstall_done:
SectionEnd
