# -*- coding: utf-8 -*-
Target amd64-unicode
Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma
CRCCheck force
ManifestDPIAware true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!define APP "dev.lupine.Lupine"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"
!define HOME "$LOCALAPPDATA\Programs\Lupine"
Name "Lupine"
OutFile "Lupine-setup.exe"
InstallDir "${HOME}"
VIProductVersion "${VERSION}.${BUILD}"
VIAddVersionKey "ProductName" "Lupine"
VIAddVersionKey "FileDescription" "Lupine Setup"
VIAddVersionKey "FileVersion" "${VERSION}.${BUILD}"
VIAddVersionKey "LegalCopyright" "Lupine contributors"

!define MUI_ICON "lupine.ico"
!define MUI_UNICON "lupine.ico"
!define MUI_WELCOMEPAGE_TITLE "Install Lupine ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Explore precision in materials research, or compare a small molecular dynamics experiment in LAMMPS and PyTorch + TensorLean.$\r$\n$\r$\nSetup installs Lupine for your account. The study works offline. Local runs need your own engine installation.$\r$\n$\r$\nIf Lupine is open, close it before continuing."
!define MUI_FINISHPAGE_TEXT "Open Lupine from the Start menu. Your engine installations and research files stay where they are."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  SetShellVarContext current
  SetRegView 64
  StrCpy $INSTDIR "${HOME}"
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion" "CurrentBuildNumber"
  ${If} $0 < 17763
    MessageBox MB_OK|MB_ICONSTOP "Lupine requires Windows 10 version 1809 or later." /SD IDOK
    Abort
  ${EndIf}
  ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
  ${If} $0 != "$INSTDIR"
    ${If} ${FileExists} "$INSTDIR\*.*"
    ${OrIf} ${FileExists} "$SMPROGRAMS\Lupine.lnk"
      MessageBox MB_OK|MB_ICONSTOP "Another Lupine folder or shortcut is already present. Rename it first." /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "Lupine"
  # Check the new binary before changing the old install.
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "Lupine\Lupine.exe"
  ClearErrors
  ExecWait '"$PLUGINSDIR\Lupine.exe" --self-test' $0
  ${If} ${Errors}
  ${OrIf} $0 != 0
    MessageBox MB_OK|MB_ICONSTOP "The bundled offline test failed. Setup stopped." /SD IDOK
    Abort
  ${EndIf}
  SetOutPath "$INSTDIR"
  ClearErrors
  CopyFiles /SILENT "$PLUGINSDIR\Lupine.exe" "$INSTDIR\Lupine.exe"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "Close Lupine and check your available space, then run setup again." /SD IDOK
    Abort
  ${EndIf}
  File "Lupine\GUIDE.txt"
  File "Lupine\RESEARCH.md"
  File "Lupine\halides.csv"
  File "Lupine\NOTICES.txt"
  File "Lupine\SHA256SUMS"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Lupine.lnk" "$INSTDIR\Lupine.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "Lupine"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" '"$INSTDIR\Lupine.exe",0'
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "Setup could not complete. Check the installation folder and try again." /SD IDOK
    Abort
  ${EndIf}
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  SetRegView 64
  ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
  ${If} $INSTDIR != "${HOME}"
  ${OrIf} $0 != "$INSTDIR"
    MessageBox MB_OK|MB_ICONSTOP "Run Uninstall.exe from your installed copy of Lupine." /SD IDOK
    Abort
  ${EndIf}
  Delete "$INSTDIR\Lupine.exe"
  ${If} ${FileExists} "$INSTDIR\Lupine.exe"
    MessageBox MB_OK|MB_ICONSTOP "Close Lupine before uninstalling." /SD IDOK
    Abort
  ${EndIf}
  Delete "$INSTDIR\GUIDE.txt"
  Delete "$INSTDIR\RESEARCH.md"
  Delete "$INSTDIR\halides.csv"
  Delete "$INSTDIR\NOTICES.txt"
  Delete "$INSTDIR\SHA256SUMS"
  # The original uninstaller can still be closing after it starts the
  # temporary copy. Keep its registry entry until the file is gone.
  StrCpy $1 25
  retry_remove:
  Delete "$INSTDIR\Uninstall.exe"
  ${If} ${FileExists} "$INSTDIR\Uninstall.exe"
    IntOp $1 $1 - 1
    ${If} $1 > 0
      Sleep 200
      Goto retry_remove
    ${EndIf}
    MessageBox MB_OK|MB_ICONSTOP "The uninstaller is in use. Try removing Lupine again." /SD IDOK
    Abort
  ${EndIf}
  Delete "$SMPROGRAMS\Lupine.lnk"
  DeleteRegKey HKCU "${KEY}"
  RMDir "$INSTDIR"
SectionEnd
