; Stock Metadata Studio — Windows installer (NSIS 3, Unicode).
; Per-user install: no administrator rights needed.
; Build: scripts/build-windows.sh  (or: makensis -DVERSION=x.y.z -DSRC=<dir with exe+dll> installer.nsi)

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef SRC
  !define SRC "..\dist\app"
!endif
!ifndef OUTFILE
  !define OUTFILE "..\dist\StockMetadataStudio-Setup-${VERSION}.exe"
!endif

!define APPNAME "Stock Metadata Studio"
!define EXENAME "StockMetadataStudio.exe"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\StockMetadataStudio"
; WebView2 Runtime client GUID (Microsoft-documented detection key)
!define WV2_GUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "${APPNAME}"
OutFile "${OUTFILE}"
!ifdef SIGN
  !uninstfinalize '"${SIGN}" "%1"' = 0
!endif
InstallDir "$LOCALAPPDATA\Programs\${APPNAME}"
InstallDirRegKey HKCU "Software\StockMetadataStudio" "InstallDir"
BrandingText "${APPNAME} ${VERSION}"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXENAME}"
!define MUI_FINISHPAGE_RUN_TEXT "Jalankan ${APPNAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Indonesian"
!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=${LANG_INDONESIAN} "ProductName" "${APPNAME}"
VIAddVersionKey /LANG=${LANG_INDONESIAN} "FileDescription" "${APPNAME} Installer"
VIAddVersionKey /LANG=${LANG_INDONESIAN} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_INDONESIAN} "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_INDONESIAN} "LegalCopyright" "MIT License"

; Close a running copy so its files can be replaced.
!macro CloseApp
  nsExec::Exec 'taskkill /IM "${EXENAME}" /F'
  Pop $0
  Sleep 500
!macroend

; Set by "/S /UPDATE" (how the app updates itself): replace the program, keep everything else as
; it is, and open the app again.
Var Update

; The app exits right after starting us. Its exe can be opened for writing once it has ended.
Function WaitForApp
  StrCpy $1 0
  ${Do}
    ClearErrors
    FileOpen $0 "$INSTDIR\${EXENAME}" a
    ${IfNot} ${Errors}
      FileClose $0
      Return
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 == 40 ; 10 seconds: it is stuck, or a second copy is open
      !insertmacro CloseApp
    ${EndIf}
    Sleep 250
  ${LoopUntil} $1 >= 60
FunctionEnd

; Any failure leaves the old program in place and opens it again.
Function UpdateFailed
  SetErrorLevel 1
  Delete "$INSTDIR\${EXENAME}.new"
  Exec '"$INSTDIR\${EXENAME}" --update-failed'
  Quit
FunctionEnd

Function ReplaceProgram
  Call WaitForApp
  SetOverwrite try
  ClearErrors
  File "/oname=${EXENAME}.new" "${SRC}\${EXENAME}"
  File "${SRC}\WebView2Loader.dll"
  ${If} ${Errors}
    Call UpdateFailed
  ${EndIf}
  Delete "$INSTDIR\${EXENAME}.old"
  ClearErrors
  Rename "$INSTDIR\${EXENAME}" "$INSTDIR\${EXENAME}.old"
  ${If} ${Errors}
    Call UpdateFailed
  ${EndIf}
  Rename "$INSTDIR\${EXENAME}.new" "$INSTDIR\${EXENAME}"
  ${If} ${Errors}
    Rename "$INSTDIR\${EXENAME}.old" "$INSTDIR\${EXENAME}"
    Call UpdateFailed
  ${EndIf}
  Delete "$INSTDIR\${EXENAME}.old"
  File "${SRC}\README.txt"
  SetOverwrite on
FunctionEnd

Section "!${APPNAME}" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  ${If} $Update == 1
    Call ReplaceProgram
  ${Else}
    !insertmacro CloseApp
    File "${SRC}\${EXENAME}"
    File "${SRC}\WebView2Loader.dll"
    File "${SRC}\README.txt"
  ${EndIf}
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APPNAME}"
  CreateShortcut "$SMPROGRAMS\${APPNAME}\${APPNAME}.lnk" "$INSTDIR\${EXENAME}"
  CreateShortcut "$SMPROGRAMS\${APPNAME}\Uninstall ${APPNAME}.lnk" "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "Software\StockMetadataStudio" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APPNAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Sulaiman-tech-web"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${EXENAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://github.com/Sulaiman-tech-web/stock-metadata-studio"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1

  ; The app window needs the Microsoft Edge WebView2 Runtime (preinstalled on Windows 11
  ; and current Windows 10). Without it the app falls back to the browser.
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WV2_GUID}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WV2_GUID}" "pv"
  ${EndIf}
  ${If} $0 == "0.0.0.0"
    StrCpy $0 ""
  ${EndIf}
  ${If} $0 == ""
  ${AndIfNot} ${Silent}
    MessageBox MB_YESNO|MB_ICONINFORMATION "Microsoft Edge WebView2 Runtime belum terpasang.$\r$\nTanpa itu aplikasi akan terbuka di browser, bukan di jendelanya sendiri.$\r$\n$\r$\nBuka halaman unduhan resmi Microsoft sekarang?" IDNO +2
      ExecShell "open" "https://developer.microsoft.com/microsoft-edge/webview2/"
  ${EndIf}
SectionEnd

Section "Shortcut di Desktop" SecDesktop
  CreateShortcut "$DESKTOP\${APPNAME}.lnk" "$INSTDIR\${EXENAME}"
SectionEnd

Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $Update 1
    SectionSetFlags ${SecDesktop} 0 ; do not bring back a Desktop shortcut the user removed
  ${EndIf}
  ${IfNot} ${Silent}
    !insertmacro MUI_LANGDLL_DISPLAY
  ${EndIf}
FunctionEnd

Function .onInstSuccess
  ${If} $Update == 1
    Exec '"$INSTDIR\${EXENAME}" --updated'
  ${EndIf}
FunctionEnd

Section "Uninstall"
  !insertmacro CloseApp
  Delete "$INSTDIR\${EXENAME}"
  Delete "$INSTDIR\${EXENAME}.old"
  Delete "$INSTDIR\${EXENAME}.new"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$DESKTOP\${APPNAME}.lnk"
  Delete "$SMPROGRAMS\${APPNAME}\${APPNAME}.lnk"
  Delete "$SMPROGRAMS\${APPNAME}\Uninstall ${APPNAME}.lnk"
  RMDir "$SMPROGRAMS\${APPNAME}"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\StockMetadataStudio"

  ; Settings (incl. API keys) and saved work are kept unless the user asks to remove them.
  MessageBox MB_YESNO|MB_ICONQUESTION "Hapus juga pengaturan (termasuk API key) dan metadata yang tersimpan?" /SD IDNO IDNO keep
    RMDir /r "$APPDATA\StockMetadataStudio"
    RMDir /r "$LOCALAPPDATA\StockMetadataStudio"
  keep:
SectionEnd

LangString DESC_Main ${LANG_INDONESIAN} "Aplikasi utama (wajib)."
LangString DESC_Main ${LANG_ENGLISH} "Main application (required)."
LangString DESC_Desktop ${LANG_INDONESIAN} "Buat shortcut di Desktop."
LangString DESC_Desktop ${LANG_ENGLISH} "Create a Desktop shortcut."
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_Main)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_Desktop)
!insertmacro MUI_FUNCTION_DESCRIPTION_END
