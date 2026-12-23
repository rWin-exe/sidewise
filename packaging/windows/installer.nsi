; The installer for Windows. It puts Sidewise into the folder of the person who runs
; it, so nobody has to be asked for a password. "/S" installs without any question.
;
;   makensis -DVERSION=0.2.0 -DFILES=folder/with/sidewise.exe -DOUT=setup.exe installer.nsi

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user
ManifestDPIAware true

!include MUI2.nsh
!include x64.nsh
!include FileFunc.nsh

!define ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Sidewise"
!define PAGE "https://github.com/rWin-exe/sidewise"

Name "Sidewise"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Sidewise"
InstallDirRegKey HKCU "${ENTRY}" "InstallLocation"
BrandingText "Sidewise ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Sidewise"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Sidewise Setup"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 rWin-exe, MIT License"

!define MUI_ICON "..\icon.ico"
!define MUI_UNICON "..\icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\sidewise.exe"

!insertmacro MUI_PAGE_LICENSE "${FILES}\LICENSE.txt"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
; The language of Windows decides; the first one is for all others.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "German"

LangString TOO_OLD ${LANG_ENGLISH} "Sidewise needs Windows 10 or later, with 64 bits."
LangString TOO_OLD ${LANG_GERMAN} "Sidewise braucht Windows 10 oder neuer mit 64 Bit."
LangString IN_USE ${LANG_ENGLISH} "Sidewise is still running. Close it and try again."
LangString IN_USE ${LANG_GERMAN} "Sidewise läuft noch. Bitte beenden und erneut versuchen."
LangString COMPARISON ${LANG_ENGLISH} "Saved comparison"
LangString COMPARISON ${LANG_GERMAN} "Gespeicherter Vergleich"

!include WinVer.nsh

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "$(TOO_OLD)" /SD IDOK
    SetErrorLevel 3
    Quit
  ${EndIf}
FunctionEnd

; A program that runs can't be written to.
!macro WAIT_FOR_THE_END un
  Function ${un}CloseFirst
    again:
      IfFileExists "$INSTDIR\sidewise.exe" 0 free
      ClearErrors
      FileOpen $0 "$INSTDIR\sidewise.exe" a
      IfErrors 0 close
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(IN_USE)" /SD IDCANCEL IDRETRY again
      SetErrorLevel 4
      Abort
    close:
      FileClose $0
    free:
  FunctionEnd
!macroend
!insertmacro WAIT_FOR_THE_END ""
!insertmacro WAIT_FOR_THE_END "un."

Section
  Call CloseFirst
  SetOutPath "$INSTDIR"
  File "${FILES}\sidewise.exe"
  File "${FILES}\LICENSE.txt"
  File "${FILES}\THIRD-PARTY.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Sidewise.lnk" "$INSTDIR\sidewise.exe"

  ; A double click on a saved comparison opens it.
  WriteRegStr HKCU "Software\Classes\.sidewise" "" "Sidewise.Comparison"
  WriteRegStr HKCU "Software\Classes\Sidewise.Comparison" "" "$(COMPARISON)"
  WriteRegStr HKCU "Software\Classes\Sidewise.Comparison\DefaultIcon" "" "$INSTDIR\sidewise.exe,0"
  WriteRegStr HKCU "Software\Classes\Sidewise.Comparison\shell\open\command" "" '"$INSTDIR\sidewise.exe" "%1"'
  ${RefreshShellIcons}

  ; The entry in the list of installed programs.
  WriteRegStr HKCU "${ENTRY}" "DisplayName" "Sidewise"
  WriteRegStr HKCU "${ENTRY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ENTRY}" "DisplayIcon" "$INSTDIR\sidewise.exe,0"
  WriteRegStr HKCU "${ENTRY}" "Publisher" "rWin-exe"
  WriteRegStr HKCU "${ENTRY}" "URLInfoAbout" "${PAGE}"
  WriteRegStr HKCU "${ENTRY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ENTRY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${ENTRY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${ENTRY}" "NoModify" 1
  WriteRegDWORD HKCU "${ENTRY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${ENTRY}" "EstimatedSize" $0
SectionEnd

Section Uninstall
  Call un.CloseFirst
  ; Only what the installer brought. The options of the person stay.
  Delete "$INSTDIR\sidewise.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Sidewise.lnk"
  DeleteRegKey HKCU "Software\Classes\.sidewise"
  DeleteRegKey HKCU "Software\Classes\Sidewise.Comparison"
  DeleteRegKey HKCU "${ENTRY}"
  ${RefreshShellIcons}
SectionEnd
