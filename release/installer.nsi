Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!define PRODUCT "SoundCloud"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\dev.scawe.desktop"

Name "${PRODUCT}"
OutFile "${OUTFILE}"
Icon "icon.ico"
UninstallIcon "icon.ico"
InstallDir "$LOCALAPPDATA\${PRODUCT}"
InstallDirRegKey HKCU "${UNINSTKEY}" "InstallLocation"
ShowInstDetails nevershow
AutoCloseWindow true

Page instfiles
UninstPage instfiles

Function .onInit
  StrCpy $0 $CMDLINE
  Push $0
  Push "/UPDATE"
  Call StrContains
  Pop $1
  StrCmp $1 "" +2
  SetSilent silent
  Push $0
  Push "/P"
  Call StrContains
  Pop $1
  StrCmp $1 "" +2
  SetSilent silent
FunctionEnd

Function StrContains
  Exch $R1
  Exch
  Exch $R2
  Push $R3
  Push $R4
  Push $R5
  StrLen $R3 $R1
  StrCpy $R4 0
  loop:
    StrCpy $R5 $R2 $R3 $R4
    StrCmp $R5 $R1 found
    StrCmp $R5 "" done
    IntOp $R4 $R4 + 1
    Goto loop
  found:
    StrCpy $R1 $R5
    Goto end
  done:
    StrCpy $R1 ""
  end:
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Exch $R1
FunctionEnd

Section "Install"
  nsExec::Exec 'taskkill /F /IM SoundCloud.exe'
  Sleep 800
  SetOutPath "$INSTDIR"
  RMDir /r "$INSTDIR\resources"
  Delete "$INSTDIR\WebView2Loader.dll"
  File "/oname=SoundCloud.exe" "${BINARY}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\SoundCloud.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\SoundCloud.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "aowshie"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  Exec '"$INSTDIR\SoundCloud.exe"'
SectionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /F /IM SoundCloud.exe'
  Delete "$INSTDIR\SoundCloud.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  DeleteRegKey HKCU "${UNINSTKEY}"
SectionEnd
