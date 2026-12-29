; EXJIN per-user Windows installer (NSIS 3.x / MUI2)
; Built by scripts\build-release.ps1 with:
;   /DVERSION=x.y.z /DPAYLOAD=<staged-exjin-win64-dir> /DICON=<icon.ico> /DOUTFILE=<EXJIN-Setup.exe>
;
; Installs into %LOCALAPPDATA%\EXJIN (no admin / UAC required) so EXJIN's
; built-in self-updater can update exjin-launcher.exe and exjin.exe in place.

Unicode True

!include "MUI2.nsh"

!ifndef VERSION
  !error "VERSION must be defined (/DVERSION=x.y.z)"
!endif
!ifndef PAYLOAD
  !error "PAYLOAD must be defined (/DPAYLOAD=path)"
!endif
!ifndef ICON
  !error "ICON must be defined (/DICON=path)"
!endif
!ifndef OUTFILE
  !error "OUTFILE must be defined (/DOUTFILE=path)"
!endif

!define APP_NAME "EXJIN"
!define DISPLAY_NAME "EXJIN"
!define PUBLISHER "EXJIN contributors (based on VODKA by skuza)"
!define WEBSITE "https://github.com/Jin990/EXJIN"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"
!define APP_KEY "Software\${APP_NAME}"

Name "${DISPLAY_NAME} ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\${APP_NAME}"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"

RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUnInstDetails show

; Modern UI configuration
!define MUI_ABORTWARNING
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TITLE "Install ${DISPLAY_NAME} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "This wizard installs ${DISPLAY_NAME} and its launcher into your user folder (no administrator rights needed).$\r$\n$\r$\nAfter installation, launch ${DISPLAY_NAME} from your Desktop or Start Menu shortcut to set up your files and start playing."
!define MUI_FINISHPAGE_RUN "$INSTDIR\exjin-launcher.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${DISPLAY_NAME}"
!define MUI_FINISHPAGE_NOAUTOCLOSE

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"

Section "Install" SecInstall
  ; Allow custom EXJIN directories (e.g. C:\...\EXJIN) while strictly
  ; blocking directory junctions and any VODKA/ExVodka installation folder.
  GetFullPathName $0 "$INSTDIR"
  ; A directory junction or reparse point must not redirect installation.
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i .r2'
  IntCmp $2 -1 check_registered
  IntOp $2 $2 & 0x400
  IntCmp $2 0 check_registered blocked blocked
  check_registered:
  ; Reject if $INSTDIR matches a registered ExVodka or VODKA InstallDir.
  ReadRegStr $3 HKCU "Software\ExVodka" "InstallDir"
  StrCmp $3 "" check_vodka_reg
  GetFullPathName $4 "$3"
  StrCmp $0 $4 blocked
  check_vodka_reg:
  ReadRegStr $3 HKCU "Software\VODKA" "InstallDir"
  StrCmp $3 "" check_files
  GetFullPathName $4 "$3"
  StrCmp $0 $4 blocked
  check_files:
  IfFileExists "$INSTDIR\vodka.exe" blocked
  IfFileExists "$INSTDIR\vodka-launcher.exe" blocked
  IfFileExists "$INSTDIR\exvodka.exe" blocked
  IfFileExists "$INSTDIR\exvodka-launcher.exe" blocked
  Goto safe
  blocked:
    IfSilent silent_block
    MessageBox MB_ICONSTOP "Cannot install EXJIN into a directory containing VODKA or ExVodka, or through a directory junction. Choose a dedicated EXJIN folder."
  silent_block:
    SetErrorLevel 1
    Abort
  safe:
  SetOutPath "$INSTDIR"

  ; Copy only the release payload; never delete user-downloaded runtimes
  ; (dlss, fsr, streamline, D3D12, xess, mfg, mods, bindings.ini) on upgrade.
  File /r "${PAYLOAD}\*.*"

  ; Save install dir for future upgrades
  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"

  ; Write uninstaller and HKCU Add/Remove Programs metadata
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Size of the files this installer ships, in KB. Measuring $INSTDIR instead
  ; would walk every runtime, mod and cache the user keeps there, which takes
  ; minutes on an upgrade and delays the shortcuts and registry entries below.
  SectionGetSize ${SecInstall} $0

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${DISPLAY_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${WEBSITE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "HelpLink" "${WEBSITE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\exjin-launcher.exe,0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0

  ; Start Menu and Desktop shortcuts (WorkingDirectory = $INSTDIR)
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\exjin-launcher.exe" "" "$INSTDIR\exjin-launcher.exe" 0
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\exjin-launcher.exe" "" "$INSTDIR\exjin-launcher.exe" 0
SectionEnd

Section "Uninstall"
  ; Remove shortcuts
  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  ; Remove only files/folders installed by VODKA (preserve user files if any)
  !include "${UNINSTALL_FILES}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR\shader-replace"
  RMDir "$INSTDIR\scripts"
  RMDir "$INSTDIR\linux"
  RMDir "$INSTDIR\licenses"
  RMDir "$INSTDIR"

  ; Clean registry entries
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
SectionEnd
