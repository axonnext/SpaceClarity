; SPDX-License-Identifier: GPL-3.0-only
; SpaceClarity Windows x64 installer, adapted from the PantryPoint ICS installer.
; Build the application, then run installer\build.ps1 from the source tree.
Unicode true
!ifdef NATIVE_SETUP
  Target amd64-unicode
!endif
AllowSkipFiles off
ManifestDPIAware true
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "x64.nsh"        ; ${RunningX64}
!include "FileFunc.nsh"   ; ${GetSize}
!include "LogicLib.nsh"   ; ${If}/${ElseIf}/${EndIf}
!include "WinMessages.nsh"
!include "WordFunc.nsh"

;--------------------------------
; Build-time helper macros
!macro RequireBuildInput FILE_PATH
  !if /FileExists "${FILE_PATH}"
  !else
    !error "Missing required build input: ${FILE_PATH}. Run installer\build.ps1 first."
  !endif
!macroend

!macro SetNativeRegistryView
  SetRegView 64
!macroend

;--------------------------------
; Product metadata
!ifndef APP_VERSION
  !error "Pass APP_VERSION from Cargo.toml."
!endif
!ifndef APP_EXE
  !error "Pass the compiled x64 SpaceClarity executable via APP_EXE."
!endif
!ifndef OUTPUT_FILE
  !error "Pass the setup destination via OUTPUT_FILE."
!endif
!ifndef RESOURCE_DIR
  !define RESOURCE_DIR ".."
!endif
!define PRODUCT_NAME "SpaceClarity"
!define DIR_NAME "SpaceClarity"
!define PRODUCT_VERSION "${APP_VERSION}"
!define PRODUCT_DISPLAY_VERSION "${APP_VERSION}"
!define PRODUCT_PUBLISHER "Michael Lauzon"
!define EXE_NAME "spaceclarity.exe"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}"
!define INSTALLER_ICON "..\assets\spaceclarity.ico"
!define HEADER_BITMAP "header.bmp"
!define WELCOME_BITMAP "welcome.bmp"

!insertmacro RequireBuildInput "${APP_EXE}"
!insertmacro RequireBuildInput "${RESOURCE_DIR}\LICENSE"
!insertmacro RequireBuildInput "${INSTALLER_ICON}"
!insertmacro RequireBuildInput "${HEADER_BITMAP}"
!insertmacro RequireBuildInput "${WELCOME_BITMAP}"

Name "${PRODUCT_NAME}"
OutFile "${OUTPUT_FILE}"
RequestExecutionLevel admin
InstallDir "$PROGRAMFILES64\${DIR_NAME}"

VIProductVersion "${PRODUCT_VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey /LANG=1033 "CompanyName" "${PRODUCT_PUBLISHER}"
VIAddVersionKey /LANG=1033 "FileDescription" "${PRODUCT_NAME} Windows x64 Setup"
VIAddVersionKey /LANG=1033 "FileVersion" "${PRODUCT_DISPLAY_VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${PRODUCT_DISPLAY_VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Copyright (C) 2026 ${PRODUCT_PUBLISHER}"

;--------------------------------
; Modern UI
!define MUI_ICON   "${INSTALLER_ICON}"
!define MUI_UNICON "${INSTALLER_ICON}"
!define MUI_ABORTWARNING

!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${HEADER_BITMAP}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${WELCOME_BITMAP}"

!insertmacro MUI_PAGE_WELCOME
Page custom ShowUpdateDetectedPage LeaveUpdateDetectedPage
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipPageDuringUpdate
!insertmacro MUI_PAGE_LICENSE "${RESOURCE_DIR}\LICENSE"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipPageDuringUpdate
!define MUI_DIRECTORYPAGE_TEXT_TOP "Choose a new program folder on a local fixed drive, or select the previous installation folder to reuse its Data directory. Upgrades use the registered installation folder."
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

;--------------------------------
; Shared state
Var ExistingInstallLocation
Var ExistingDisplayVersion
Var SetupMode
Var DirError

;--------------------------------
; Helper functions
Function SetDefaultInstallDir
  StrCpy $INSTDIR "$PROGRAMFILES64\${DIR_NAME}"
FunctionEnd

Function ResolveInstallDir
  !insertmacro SetNativeRegistryView
  ReadRegStr $ExistingInstallLocation HKLM "${UNINST_KEY}" "InstallLocation"
  ReadRegStr $ExistingDisplayVersion HKLM "${UNINST_KEY}" "DisplayVersion"
  ${If} $ExistingInstallLocation != ""
    StrCpy $INSTDIR $ExistingInstallLocation
  ${ElseIf} $INSTDIR == ""
    Call SetDefaultInstallDir
  ${EndIf}
FunctionEnd

Function DetermineSetupMode
  StrCpy $SetupMode "install"

  ${If} $ExistingInstallLocation == ""
    Return
  ${EndIf}

  ${If} $ExistingDisplayVersion == ""
    StrCpy $ExistingDisplayVersion "unknown"
    StrCpy $SetupMode "update"
    Return
  ${EndIf}

  ${VersionCompare} "${PRODUCT_VERSION}" "$ExistingDisplayVersion" $0
  ${If} $0 == 1
    StrCpy $SetupMode "update"
  ${ElseIf} $0 == 0
    StrCpy $SetupMode "reinstall"
  ${Else}
    MessageBox MB_ICONEXCLAMATION|MB_OK "A newer version of ${PRODUCT_NAME} is already installed.$\r$\n$\r$\nInstalled version: $ExistingDisplayVersion$\r$\nThis setup version: ${PRODUCT_DISPLAY_VERSION}$\r$\n$\r$\nSetup will now exit." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
FunctionEnd

Function SkipPageDuringUpdate
  ${If} $SetupMode == "update"
    Abort
  ${EndIf}
FunctionEnd

Function ShowUpdateDetectedPage
  ${If} $SetupMode != "update"
    Abort
  ${EndIf}

  !insertmacro MUI_HEADER_TEXT "Update ${PRODUCT_NAME}" "Setup found an older installed version."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 86u "Setup found an existing ${PRODUCT_NAME} installation.$\r$\n$\r$\nInstalled version: $ExistingDisplayVersion$\r$\nSetup version: ${PRODUCT_DISPLAY_VERSION}$\r$\nInstall location: $INSTDIR$\r$\n$\r$\nYour settings and reports are stored in your account's folder under $INSTDIR\Data."
  Pop $0

  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:Update"
  nsDialogs::Show
FunctionEnd

Function LeaveUpdateDetectedPage
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:Next >"
FunctionEnd

; Perform only inexpensive path checks while the directory chooser is open.
; Before any privileged writes, the embedded helper checks all ancestors and
; creates a protected destination using an explicit Windows security descriptor.
Function .onVerifyInstDir
  GetFullPathName $0 "$INSTDIR"
  ${GetRoot} "$0" $1
  ${If} $0 == "$1\"
    Abort
  ${EndIf}
  System::Call 'kernel32::GetDriveTypeW(w "$1\") i.r2'
  ${If} $2 != 3
    Abort
  ${EndIf}
  ${If} $ExistingInstallLocation != ""
  ${AndIf} $0 != $ExistingInstallLocation
    Abort
  ${EndIf}
FunctionEnd

!macro CheckProgramFolder mode
  InitPluginsDir
  File "/oname=$PLUGINSDIR\prepare-install-dir.ps1" "prepare-install-dir.ps1"
  System::Call 'kernel32::SetEnvironmentVariableW(w "SPACECLARITY_SETUP_DEST", w "$INSTDIR") i.r0'
  ${If} $0 == 0
    SetErrorLevel 1
    Abort "Could not verify the program folder."
  ${EndIf}
  nsExec::ExecToStack '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\prepare-install-dir.ps1" -Mode ${mode}'
  Pop $0
  Pop $DirError
  System::Call 'kernel32::SetEnvironmentVariableW(w "SPACECLARITY_SETUP_DEST", p 0)'
  ${If} $0 != 0
    MessageBox MB_ICONSTOP|MB_OK "Could not use the selected program folder.$\r$\n$\r$\n$DirError" /SD IDOK
    SetErrorLevel 1
    Abort "$DirError"
  ${EndIf}
!macroend

; Query running processes using the system copy of tasklist. The filtered CSV
; format starts with a quoted image name for a match, or a message for no match.
!macro CheckRunning prefix
Function ${prefix}AbortIfSpaceClarityRunning
  nsExec::ExecToStack '"$SYSDIR\tasklist.exe" /NH /FO CSV /FI "IMAGENAME eq ${EXE_NAME}"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    MessageBox MB_ICONEXCLAMATION|MB_OK "Could not check whether ${PRODUCT_NAME} is running. Close the application and retry." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ; tasklist can prefix the first output row with a blank line.
  StrCpy $2 0
  ${Do}
    StrCpy $3 $1 1 $2
    ${If} $3 != "$\r"
    ${AndIf} $3 != "$\n"
    ${AndIf} $3 != " "
    ${AndIf} $3 != "$\t"
      ${ExitDo}
    ${EndIf}
    IntOp $2 $2 + 1
  ${Loop}
  ${If} $3 == '"'
    MessageBox MB_ICONEXCLAMATION|MB_OK "Close ${PRODUCT_NAME}, including its notification area icon, before continuing." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
FunctionEnd
!macroend
!insertmacro CheckRunning ""
!insertmacro CheckRunning "un."

Function CreateAppShortcuts
  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\${EXE_NAME}" "" "$INSTDIR\${EXE_NAME}" 0
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall ${PRODUCT_NAME}.lnk" "$INSTDIR\uninstall.exe" "" "$INSTDIR\uninstall.exe" 0
  CreateShortCut "$DESKTOP\${PRODUCT_NAME}.lnk" "$INSTDIR\${EXE_NAME}" "" "$INSTDIR\${EXE_NAME}" 0
FunctionEnd

Function WriteArpEntries
  !insertmacro SetNativeRegistryView
  ; DisplayName carries the user-facing version; DisplayVersion
  ; must stay numeric because ResolveInstallDir reads it back into
  ; ${VersionCompare} to classify the next setup run as update/reinstall/older.
  WriteRegStr   HKLM "${UNINST_KEY}" "DisplayName"          "${PRODUCT_NAME} ${PRODUCT_DISPLAY_VERSION}"
  WriteRegStr   HKLM "${UNINST_KEY}" "DisplayVersion"       "${PRODUCT_VERSION}"
  WriteRegStr   HKLM "${UNINST_KEY}" "Publisher"            "${PRODUCT_PUBLISHER}"
  WriteRegStr   HKLM "${UNINST_KEY}" "DisplayIcon"          "$\"$INSTDIR\${EXE_NAME}$\",0"
  WriteRegStr   HKLM "${UNINST_KEY}" "InstallLocation"      "$INSTDIR"
  WriteRegStr   HKLM "${UNINST_KEY}" "URLInfoAbout"         "https://github.com/axonnext/SpaceClarity"
  WriteRegStr   HKLM "${UNINST_KEY}" "InstallSource"        "$EXEDIR"
  WriteRegStr   HKLM "${UNINST_KEY}" "UninstallString"      "$\"$INSTDIR\uninstall.exe$\""
  WriteRegStr   HKLM "${UNINST_KEY}" "QuietUninstallString" "$\"$INSTDIR\uninstall.exe$\" /S"
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoModify"             1
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoRepair"             1

  SectionGetSize 0 $0
  WriteRegDWORD HKLM "${UNINST_KEY}" "EstimatedSize" "$0"
FunctionEnd

; Use the same explicit manifest for install and uninstall. Additional
; dictionaries or other files placed here by the user survive uninstall.
!macro ResourceFiles action
  !insertmacro ${action} "." "demo-sample_report.axn2"
  !insertmacro ${action} "." "ThirdParty.txt"
  !insertmacro ${action} "." "SpaceClarity-Help.html"
  !insertmacro ${action} "." "LICENSE"
  !insertmacro ${action} "." "GPLv3.html"
  !insertmacro ${action} "Languages" "en.axn2"
  !insertmacro ${action} "Languages" "fr-CA.axn2"
  !insertmacro ${action} "Languages" "ru.axn2"
  !insertmacro ${action} "Languages" "vi.axn2"
  !insertmacro ${action} "Languages" "pt-BR.axn2"
  !insertmacro ${action} "Languages" "zh-CN.axn2"
  !insertmacro ${action} "Languages" "SpaceClarity-Translation-Guide.html"
!macroend

!macro InstallResource subdir filename
  SetOutPath "$INSTDIR\${subdir}"
  File "${RESOURCE_DIR}\${subdir}\${filename}"
!macroend

!macro RemoveResource subdir filename
  ${If} ${FileExists} "$INSTDIR\${subdir}\${filename}"
    ClearErrors
    Delete "$INSTDIR\${subdir}\${filename}"
    ${If} ${Errors}
      MessageBox MB_OK|MB_ICONSTOP "Could not remove ${filename}. Close any program using the file and run the uninstaller again." /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
  ${EndIf}
!macroend

Function un.RemoveInstallArtifacts
  !insertmacro RemoveResource "." "${EXE_NAME}"
  !insertmacro ResourceFiles RemoveResource
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR\Languages"
  ; Leave Data and each account's private files in place for reinstallation.
  RMDir "$INSTDIR"
FunctionEnd

Function un.RemoveShortcuts
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall ${PRODUCT_NAME}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
  Delete "$DESKTOP\${PRODUCT_NAME}.lnk"
FunctionEnd

;--------------------------------
; Initialization
Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONEXCLAMATION|MB_OK "SpaceClarity requires 64-bit Windows." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  SetShellVarContext all
  !insertmacro SetNativeRegistryView
  Call ResolveInstallDir
  Call DetermineSetupMode
  Call AbortIfSpaceClarityRunning
FunctionEnd

Function un.onInit
  SetShellVarContext all
  !insertmacro SetNativeRegistryView
  ReadRegStr $ExistingInstallLocation HKLM "${UNINST_KEY}" "InstallLocation"
  ${If} $ExistingInstallLocation == ""
    MessageBox MB_ICONEXCLAMATION|MB_OK "Could not find the registered SpaceClarity installation." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  GetFullPathName $0 "$INSTDIR"
  GetFullPathName $1 "$ExistingInstallLocation"
  ${If} $0 != $1
    SetErrorLevel 1
    Abort "Use the registered SpaceClarity uninstaller."
  ${EndIf}
  !insertmacro CheckProgramFolder Remove
  Call un.AbortIfSpaceClarityRunning
FunctionEnd

;--------------------------------
; Install
Section "SpaceClarity" SecApp
  SectionIn RO
  ${If} $ExistingInstallLocation != ""
    GetFullPathName $0 "$INSTDIR"
    GetFullPathName $1 "$ExistingInstallLocation"
    ${If} $0 != $1
      SetErrorLevel 1
      Abort "Use the registered SpaceClarity installation folder."
    ${EndIf}
    !insertmacro CheckProgramFolder Repair
  ${Else}
    !insertmacro CheckProgramFolder Install
  ${EndIf}

  SetOutPath "$INSTDIR"
  ; Register the new copy
  ; before extracting so a partial installation can be repaired or removed.
  ClearErrors
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "Could not initialise the SpaceClarity installation."
  ${EndIf}
  SetOverwrite on
  File "/oname=${EXE_NAME}" "${APP_EXE}"
  !insertmacro ResourceFiles InstallResource
  SetOutPath "$INSTDIR"
  ClearErrors
  Call CreateAppShortcuts
  Call WriteArpEntries
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "Could not register SpaceClarity. Rerun setup to repair the installation."
  ${EndIf}
SectionEnd

;--------------------------------
; Uninstall
Section "Uninstall"
  Call un.RemoveInstallArtifacts
  Call un.RemoveShortcuts
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpaceClarity"
  ${If} $0 == '"$INSTDIR\${EXE_NAME}" --background'
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpaceClarity"
  ${EndIf}
  !insertmacro SetNativeRegistryView
  DeleteRegKey HKLM "${UNINST_KEY}"
SectionEnd
