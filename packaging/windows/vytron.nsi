; VYTRON Windows installer (NSIS 3.x)
;
; Build with scripts/build-windows-installer.sh, which passes the release
; executable path in. Produces dist/Vytron-Setup-x64.exe.

Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"

!ifndef EXE_PATH
  !define EXE_PATH "../../target/x86_64-pc-windows-gnu/release/vytron.exe"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "../../dist/Vytron-Setup-x64.exe"
!endif
!ifndef LICENSE_PATH
  !define LICENSE_PATH "../../LICENSE"
!endif

!define APP_NAME       "VYTRON"
!define APP_VERSION    "0.3.0"
!define APP_PUBLISHER  "VYTRON LABS"
!define APP_TAGLINE    "Revive your hardware. Redefine your performance."
!define APP_EXE        "vytron.exe"
!define APP_REGKEY     "Software\VYTRON LABS\VYTRON"
!define APP_UNINSTKEY  "Software\Microsoft\Windows\CurrentVersion\Uninstall\VYTRON"

Name "${APP_NAME} ${APP_VERSION}"
BrandingText "${APP_PUBLISHER} — ${APP_TAGLINE}"
OutFile "${OUT_FILE}"
; Per-user installation: no administrator rights and no UAC prompt. The app
; itself never needs elevation, so neither does installing it.
InstallDir "$LOCALAPPDATA\Programs\VYTRON"
InstallDirRegKey HKCU "${APP_REGKEY}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32

VIProductVersion "0.3.0.0"
VIAddVersionKey /LANG=1033 "ProductName"     "${APP_NAME}"
VIAddVersionKey /LANG=1033 "ProductVersion"  "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "CompanyName"     "${APP_PUBLISHER}"
VIAddVersionKey /LANG=1033 "FileDescription" "${APP_NAME} installer"
VIAddVersionKey /LANG=1033 "FileVersion"     "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright"  "Licensed under the Apache License 2.0"
VIAddVersionKey /LANG=1033 "Comments"        "System intelligence and optimization. No telemetry, no account."

!define MUI_ICON "../../assets/windows/vytron.ico"
!define MUI_UNICON "../../assets/windows/vytron.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Launch VYTRON"
!define MUI_WELCOMEPAGE_TITLE "${APP_NAME} ${APP_VERSION}"
!define MUI_WELCOMEPAGE_TEXT "VYTRON analyses this computer's hardware, monitors it, and offers small, reversible optimizations for older machines.$\r$\n$\r$\nNo account and no telemetry. It reads the public tweak library over HTTPS only when you open the Tweak Library page.$\r$\n$\r$\nClick Next to choose where it is installed."

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "VYTRON application (required)" SEC_APP
  SectionIn RO
  SetOutPath "$INSTDIR"
  SetOverwrite on

  File "${EXE_PATH}"
  File "${LICENSE_PATH}"

  ; Remove a shortcut from a previous installation before recreating it.
  WriteRegStr HKCU "${APP_REGKEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${APP_REGKEY}" "Version" "${APP_VERSION}"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "${APP_UNINSTKEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${APP_UNINSTKEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${APP_UNINSTKEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${APP_UNINSTKEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${APP_UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${APP_UNINSTKEY}" "UninstallString" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${APP_UNINSTKEY}" "QuietUninstallString" "$INSTDIR\Uninstall.exe /S"
  WriteRegDWORD HKCU "${APP_UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${APP_UNINSTKEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${APP_UNINSTKEY}" "EstimatedSize" "$0"
SectionEnd

Section "Start Menu shortcut" SEC_STARTMENU
  CreateDirectory "$SMPROGRAMS\VYTRON"
  CreateShortcut "$SMPROGRAMS\VYTRON\VYTRON.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
  CreateShortcut "$SMPROGRAMS\VYTRON\Uninstall VYTRON.lnk" "$INSTDIR\Uninstall.exe"
SectionEnd

Section /o "Desktop shortcut" SEC_DESKTOP
  CreateShortcut "$DESKTOP\VYTRON.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

LangString DESC_SEC_APP ${LANG_ENGLISH} "The VYTRON application and its local database support files."
LangString DESC_SEC_STARTMENU ${LANG_ENGLISH} "Add VYTRON to the Start Menu."
LangString DESC_SEC_DESKTOP ${LANG_ENGLISH} "Place a VYTRON shortcut on the desktop."

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_APP} $(DESC_SEC_APP)
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_STARTMENU} $(DESC_SEC_STARTMENU)
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_DESKTOP} $(DESC_SEC_DESKTOP)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  ; 64-bit only: VYTRON is shipped and tested for x64 Windows.
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP|MB_OK "VYTRON requires 64-bit Windows. This installer does not support 32-bit or ARM systems."
    Abort
  ${EndIf}
  SetRegView 64
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  ; The user's database, logs and exports live in %APPDATA%\VYTRON and are
  ; intentionally kept so that reinstalling preserves the change journal.
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\VYTRON\VYTRON.lnk"
  Delete "$SMPROGRAMS\VYTRON\Uninstall VYTRON.lnk"
  RMDir "$SMPROGRAMS\VYTRON"
  Delete "$DESKTOP\VYTRON.lnk"

  DeleteRegKey HKCU "${APP_UNINSTKEY}"
  DeleteRegKey HKCU "${APP_REGKEY}"

  MessageBox MB_ICONINFORMATION|MB_OK "VYTRON has been removed.$\r$\n$\r$\nYour local data (change journal, benchmark history and settings) is kept in %APPDATA%\VYTRON. Delete that folder if you also want to remove it."
SectionEnd
