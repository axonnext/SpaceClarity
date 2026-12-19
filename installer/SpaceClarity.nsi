; SPDX-License-Identifier: GPL-3.0-only
; SpaceClarity Windows x64 installer, adapted from the PantryPoint ICS installer.
; Build the application, then run installer\build.ps1 from the source tree.
!if ${NSIS_PACKEDVERSION} < 0x03012000
  !error "SpaceClarity requires NSIS 3.12 or later."
!endif
Unicode true
Target amd64-unicode
AllowSkipFiles off
ManifestDPIAware true
ManifestSupportedOS all
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "x64.nsh"        ; ${RunningX64}
!include "FileFunc.nsh"   ; ${GetSize}
!include "LogicLib.nsh"   ; ${If}/${ElseIf}/${EndIf}
!include "WinMessages.nsh"
!include "WinVer.nsh"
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
!ifndef SETUP_GUARD
  !error "Pass the compiled x64 folder guard via SETUP_GUARD."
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
!insertmacro RequireBuildInput "${SETUP_GUARD}"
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
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipPageForRegisteredCopy
!define MUI_COMPONENTSPAGE_NODESC
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipPageForRegisteredCopy
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE VerifySelectedDirectory
!define MUI_DIRECTORYPAGE_TEXT_TOP "$(ChooseFolder)"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(KeepReports)"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "Vietnamese"
!insertmacro MUI_LANGUAGE "SimpChinese"
Var DirDetail
!include /CHARSET=UTF8 "setup-languages.nsh"

;--------------------------------
; Shared state
Var ExistingInstallLocation
Var ExistingDisplayVersion
Var SetupMode
Var DirError
Var GuardMode
; The registration exactly as it was read under the setup lock.
Var RegisteredLocation
Var RegisteredVersion

;--------------------------------
; Helper functions
Function SetDefaultInstallDir
  StrCpy $INSTDIR "$PROGRAMFILES64\${DIR_NAME}"
FunctionEnd

Function ResolveInstallDir
  !insertmacro SetNativeRegistryView
  ReadRegStr $ExistingInstallLocation HKLM "${UNINST_KEY}" "InstallLocation"
  ReadRegStr $ExistingDisplayVersion HKLM "${UNINST_KEY}" "DisplayVersion"
  StrCpy $RegisteredLocation $ExistingInstallLocation
  StrCpy $RegisteredVersion $ExistingDisplayVersion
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
    StrCpy $ExistingDisplayVersion "?"
    StrCpy $SetupMode "update"
    Return
  ${EndIf}

  ${VersionCompare} "${PRODUCT_VERSION}" "$ExistingDisplayVersion" $0
  ${If} $0 == 1
    StrCpy $SetupMode "update"
  ${ElseIf} $0 == 0
    StrCpy $SetupMode "reinstall"
  ${Else}
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(NewerInstalled)$\r$\n$\r$\n$ExistingDisplayVersion > ${PRODUCT_DISPLAY_VERSION}" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
FunctionEnd

Function SkipPageDuringUpdate
  ${If} $SetupMode == "update"
    Abort
  ${EndIf}
FunctionEnd

Function SkipPageForRegisteredCopy
  ${If} $ExistingInstallLocation != ""
    Abort
  ${EndIf}
FunctionEnd

Function ShowUpdateDetectedPage
  ${If} $SetupMode != "update"
    Abort
  ${EndIf}

  !insertmacro MUI_HEADER_TEXT "$(UpdateTitle)" "$(UpdateSubtitle)"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 86u "$(UpdateLocation)$\r$\n$\r$\n$ExistingDisplayVersion -> ${PRODUCT_DISPLAY_VERSION}$\r$\n$INSTDIR"
  Pop $0

  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(UpdateButton)"
  nsDialogs::Show
FunctionEnd

Function LeaveUpdateDetectedPage
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(^NextBtn)"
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

; The guard returns numeric reasons. Only the optional path or Windows
; session number comes from the helper. All prose uses the Setup language.
!macro FolderGuard prefix
Function ${prefix}CheckProgramFolder
  InitPluginsDir
  File "/oname=$PLUGINSDIR\setup-guard.exe" "${SETUP_GUARD}"
  System::Call 'kernel32::SetEnvironmentVariableW(w "SPACECLARITY_SETUP_DEST", w "$INSTDIR") i.r0'
  ${If} $0 == 0
    SetErrorLevel 1
    Abort "$(FolderCheckFailed)"
  ${EndIf}
  nsExec::ExecToStack '"$PLUGINSDIR\setup-guard.exe" $GuardMode'
  Pop $0
  Pop $DirDetail
  System::Call 'kernel32::SetEnvironmentVariableW(w "SPACECLARITY_SETUP_DEST", p 0)'
  ${If} $0 == "0"
    Return
  ${EndIf}
  ; Match Reason in setup_guard.rs. On a launch failure, never proceed
  ; without validating the target and never expose untranslated output.
  ${Switch} $0
    ${Case} 10
      StrCpy $DirError "$(GuardFixedDrive)"
      ${Break}
    ${Case} 11
      StrCpy $DirError "$(GuardFileSystem)"
      ${Break}
    ${Case} 12
      StrCpy $DirError "$(GuardDesktop)"
      ${Break}
    ${Case} 13
      StrCpy $DirError "$(GuardPlainPath)"
      ${Break}
    ${Case} 14
      StrCpy $DirError "$(GuardAccess)"
      ${Break}
    ${Case} 15
      StrCpy $DirError "$(GuardOwner)"
      ${Break}
    ${Case} 16
      StrCpy $DirError "$(GuardRights)"
      ${Break}
    ${Case} 17
      StrCpy $DirError "$(GuardOccupied)"
      ${Break}
    ${Case} 18
      StrCpy $DirError "$(GuardRunning)"
      ${Break}
    ${Case} 19
      StrCpy $DirError "$(GuardProcess)"
      ${Break}
    ${Case} 20
      StrCpy $DirError "$(GuardUnexpected)"
      ${Break}
    ${Case} 22
      StrCpy $DirError "$(GuardDataAcl)"
      ${Break}
    ${Case} 23
      StrCpy $DirError "$(GuardMarker)"
      ${Break}
    ${Case} 24
      StrCpy $DirError "$(GuardDictionary)"
      ${Break}
    ${Case} 25
      StrCpy $DirError "$(GuardConflict)"
      ${Break}
    ${Case} 26
      StrCpy $DirError "$(GuardCreate)"
      ${Break}
    ${Case} 27
      StrCpy $DirError "$(GuardUnusable)"
      ${Break}
    ${Case} 28
      StrCpy $DirError "$(GuardItem)"
      ${Break}
    ${Case} 29
      StrCpy $DirError "$(GuardProtect)"
      ${Break}
    ${Default}
      StrCpy $DirError "$(FolderCheckFailed)"
      ${If} $0 == "error"
        ; nsExec could not start the helper.
        StrCpy $DirError "$(HelperStart)"
      ${ElseIf} $0 != "timeout"
        ; Show the exit status in hexadecimal, never the helper's output.
        ; Windows ends a helper that cannot load a DLL with 0xC0000135.
        IntFmt $DirDetail "0x%08X" $0
        ${If} $DirDetail == "0xC0000135"
          StrCpy $DirError "$(HelperStart)"
        ${EndIf}
        StrCpy $DirError "$DirError$\r$\n$\r$\n$(ErrorCode)"
      ${EndIf}
      StrCpy $DirDetail ""
  ${EndSwitch}
  ; An update or removal cannot choose another folder. Say what changed in
  ; the registered installation and that an administrator must undo it.
  ${If} $GuardMode == "Repair"
  ${OrIf} $GuardMode == "Remove"
    ${Switch} $0
      ${Case} 10
        StrCpy $DirError "$(GuardRegisteredLocation)"
        ${Break}
      ${Case} 11
        StrCpy $DirError "$(GuardRegisteredLocation)"
        ${Break}
      ${Case} 12
        StrCpy $DirError "$(GuardRegisteredLocation)"
        ${Break}
      ${Case} 13
        StrCpy $DirError "$(GuardInstalledPath)"
        ${Break}
      ${Case} 15
        StrCpy $DirError "$(GuardInstalledOwner)"
        ${Break}
      ${Case} 16
        StrCpy $DirError "$(GuardInstalledRights)"
        ${Break}
      ${Case} 17
        StrCpy $DirError "$(GuardRegisteredLocation)"
        ${Break}
      ${Case} 27
        StrCpy $DirError "$(GuardInstalledUnusable)"
        ${Break}
    ${EndSwitch}
    ${If} $0 == 13
    ${OrIf} $0 == 15
    ${OrIf} $0 == 16
    ${OrIf} $0 == 27
      ${If} $GuardMode == "Remove"
        StrCpy $DirError "$DirError$\r$\n$(RestoreBeforeRemoval)"
      ${Else}
        StrCpy $DirError "$DirError$\r$\n$(RestoreBeforeUpdate)"
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ; After the files are written, any failure means one of them could not be
  ; protected. Setup has registered the copy, so it can be removed or repaired.
  ${If} $GuardMode == "Confirm"
  ${AndIf} $0 >= 10
  ${AndIf} $0 <= 29
    StrCpy $DirError "$(GuardProtect)"
  ${EndIf}
  ${If} $DirDetail != ""
  ${AndIf} $0 != 18
    StrCpy $DirError "$DirError$\r$\n$\r$\n$DirDetail"
  ${EndIf}
  ${If} $GuardMode == "Remove"
    MessageBox MB_ICONSTOP|MB_OK "$(RemoveCheckFailed)$\r$\n$\r$\n$DirError" /SD IDOK
  ${Else}
    MessageBox MB_ICONSTOP|MB_OK "$(CheckFailed)$\r$\n$\r$\n$DirError" /SD IDOK
  ${EndIf}
  ${If} $GuardMode == "Verify"
    ; Return to the directory page. No directories have been created.
    Abort
  ${EndIf}
  SetErrorLevel 1
  Abort "$DirError"
FunctionEnd
!macroend

!insertmacro FolderGuard ""
!insertmacro FolderGuard "un."

!macro CheckProgramFolder mode
  StrCpy $GuardMode "${mode}"
  !if "${mode}" == "Remove"
    Call un.CheckProgramFolder
  !else
    Call CheckProgramFolder
  !endif
!macroend

Function VerifySelectedDirectory
  !insertmacro CheckProgramFolder Verify
FunctionEnd

; One Setup or uninstaller at a time on this PC, in every session, so two of
; them never act on what each read before the other changed it. Windows
; releases the lock when the process ends, however it ends.
!macro SetupLock un
Function ${un}TakeSetupLock
  System::Call 'kernel32::CreateMutexW(p 0, i 1, w "Global\SpaceClarity-Setup") p .r0 ?e'
  Pop $1
  ${If} $0 P= 0
  ${OrIf} $1 = 183 ; ERROR_ALREADY_EXISTS
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(SetupBusy)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
FunctionEnd

; Read the registration again just before changing any file. A program that
; doesn't take the lock, such as an earlier Setup, may have changed it.
Function ${un}CheckRegistration
  !insertmacro SetNativeRegistryView
  ReadRegStr $0 HKLM "${UNINST_KEY}" "InstallLocation"
  ReadRegStr $1 HKLM "${UNINST_KEY}" "DisplayVersion"
  ${If} $0 != $RegisteredLocation
  ${OrIf} $1 != $RegisteredVersion
    SetErrorLevel 1
    Abort "$(SetupChanged)"
  ${EndIf}
FunctionEnd
!macroend
!insertmacro SetupLock ""
!insertmacro SetupLock "un."

!macro RequireAdministrator
  UserInfo::GetAccountType
  Pop $0
  ${If} $0 != "Admin"
    MessageBox MB_ICONSTOP|MB_OK "$(NeedAdministrator)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
!macroend

; Whether a shortcut opens exactly the given program, with no arguments.
; Push the shortcut, then the program. Leaves 1 or 0 on the stack. A missing
; or unreadable shortcut gives 0.
!macro OwnShortcut un
Function ${un}OwnShortcut
  Exch $1
  Exch
  Exch $0
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  StrCpy $6 0
  ${If} ${FileExists} "$0"
    ; CLSID_ShellLink and IID_IShellLinkW
    System::Call "ole32::CoCreateInstance(g '{00021401-0000-0000-C000-000000000046}', p 0, i 1, g '{000214F9-0000-0000-C000-000000000046}', *p .r2) i .r5"
    ${If} $5 = 0
      ; IID_IPersistFile, then Load with STGM_READ
      System::Call "$2->0(g '{0000010B-0000-0000-C000-000000000046}', *p .r3) i .r5"
      ${If} $5 = 0
        System::Call "$3->5(w r0, i 0) i .r5"
        ${If} $5 = 0
          ; IShellLinkW::GetPath, then GetArguments
          System::Call "$2->3(w .r4, i ${NSIS_MAX_STRLEN}, p 0, i 0) i .r5"
          ${If} $5 = 0
          ${AndIf} $4 != ""
            GetFullPathName $4 "$4"
            GetFullPathName $5 "$1"
            ${If} $4 == $5
              System::Call "$2->10(w .r4, i ${NSIS_MAX_STRLEN}) i .r5"
              ${If} $5 = 0
              ${AndIf} $4 == ""
                StrCpy $6 1
              ${EndIf}
            ${EndIf}
          ${EndIf}
        ${EndIf}
        System::Call "$3->2()"
      ${EndIf}
      System::Call "$2->2()"
    ${EndIf}
  ${EndIf}
  StrCpy $0 $6
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Exch
  Pop $1
  Exch $0
FunctionEnd
!macroend
!insertmacro OwnShortcut ""
!insertmacro OwnShortcut "un."

; Create or refresh a shortcut only if it is missing or already opens this
; program, so a shortcut someone else made under the same name stays as it
; is. Records whether Setup owns it. Push the shortcut, program and record.
Function PlaceShortcut
  Exch $2
  Exch
  Exch $1
  Exch 2
  Exch $0
  Push $3
  StrCpy $3 1
  ${If} ${FileExists} "$0"
    Push $0
    Push $1
    Call OwnShortcut
    Pop $3
  ${EndIf}
  ${If} $3 = 1
    CreateShortCut "$0" "$1" "" "$1" 0
  ${EndIf}
  WriteRegDWORD HKLM "${UNINST_KEY}" "$2" $3
  Pop $3
  Pop $0
  Pop $2
  Pop $1
FunctionEnd

Function CreateAppShortcuts
  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  Push "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  Push "$INSTDIR\${EXE_NAME}"
  Push "ShortcutStartMenu"
  Call PlaceShortcut
  Push "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall ${PRODUCT_NAME}.lnk"
  Push "$INSTDIR\uninstall.exe"
  Push "ShortcutUninstall"
  Call PlaceShortcut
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
      MessageBox MB_OK|MB_ICONSTOP "$(CannotRemove)$\r$\n$\r$\n${filename}" /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
  ${EndIf}
!macroend

Function un.RemoveInstallArtifacts
  !insertmacro RemoveResource "." "${EXE_NAME}"
  !insertmacro ResourceFiles RemoveResource
FunctionEnd

; Stop, with SpaceClarity still registered and its uninstaller in place, if
; a file can't be removed. Running the uninstaller again then finishes.
!macro RemoveOrStop path
  ClearErrors
  Delete "${path}"
  ${If} ${Errors}
  ${OrIf} ${FileExists} "${path}"
    MessageBox MB_OK|MB_ICONSTOP "$(CannotRemove)$\r$\n$\r$\n${path}" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
!macroend

; The uninstaller goes last of the files, so anything left before this
; point can still be removed by running it again. A copy that runs in place
; can't remove itself; Windows removes it at the next restart, and Setup
; replaces it if SpaceClarity is installed again first.
Function un.RemoveUninstaller
  ${If} ${FileExists} "$INSTDIR\uninstall.exe"
    GetFullPathName $0 "$EXEPATH"
    GetFullPathName $1 "$INSTDIR\uninstall.exe"
    ${If} $0 == $1
      Delete /REBOOTOK "$INSTDIR\uninstall.exe"
    ${Else}
      !insertmacro RemoveOrStop "$INSTDIR\uninstall.exe"
    ${EndIf}
  ${EndIf}
  RMDir "$INSTDIR\Languages"
  ; Each account's files stay in its own profile. Leave a Data folder kept
  ; from an earlier version, any old account files in it and any added
  ; languages in place.
  RMDir "$INSTDIR"
FunctionEnd

; Windows lists SpaceClarity until its registration is gone. If it can't be
; removed, say so and how to finish.
Function un.RemoveRegistration
  ClearErrors
  DeleteRegKey HKLM "${UNINST_KEY}"
  ClearErrors
  ReadRegStr $0 HKLM "${UNINST_KEY}" "InstallLocation"
  ${IfNot} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "$(StillListed)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
FunctionEnd

; Remove a shortcut only if Setup's record says Setup made it and it still
; opens this program. Push the shortcut, the program and the record.
Function un.RemoveShortcut
  Exch $2
  Exch
  Exch $1
  Exch 2
  Exch $0
  Push $3
  ClearErrors
  ReadRegDWORD $3 HKLM "${UNINST_KEY}" "$2"
  ${If} ${Errors}
    StrCpy $3 0
  ${EndIf}
  ${If} $3 = 1
    Push $0
    Push $1
    Call un.OwnShortcut
    Pop $3
    ${If} $3 = 1
      !insertmacro RemoveOrStop "$0"
    ${EndIf}
  ${EndIf}
  Pop $3
  Pop $0
  Pop $2
  Pop $1
FunctionEnd

Function un.RemoveShortcuts
  Push "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  Push "$INSTDIR\${EXE_NAME}"
  Push "ShortcutStartMenu"
  Call un.RemoveShortcut
  Push "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall ${PRODUCT_NAME}.lnk"
  Push "$INSTDIR\uninstall.exe"
  Push "ShortcutUninstall"
  Call un.RemoveShortcut
  ; Only an empty folder is removed.
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
  Push "$DESKTOP\${PRODUCT_NAME}.lnk"
  Push "$INSTDIR\${EXE_NAME}"
  Push "ShortcutDesktop"
  Call un.RemoveShortcut
FunctionEnd

;--------------------------------
; Initialization
Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(NeedWindows)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  !insertmacro RequireAdministrator
  ; Take the lock before reading anything about the installed copy.
  Call TakeSetupLock
  SetShellVarContext all
  !insertmacro SetNativeRegistryView
  Call ResolveInstallDir
  Call DetermineSetupMode
FunctionEnd

Function un.onInit
  !insertmacro RequireAdministrator
  Call un.TakeSetupLock
  SetShellVarContext all
  !insertmacro SetNativeRegistryView
  ReadRegStr $ExistingInstallLocation HKLM "${UNINST_KEY}" "InstallLocation"
  ReadRegStr $RegisteredVersion HKLM "${UNINST_KEY}" "DisplayVersion"
  StrCpy $RegisteredLocation $ExistingInstallLocation
  ${If} $ExistingInstallLocation == ""
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(MissingRegistration)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  GetFullPathName $0 "$INSTDIR"
  GetFullPathName $1 "$ExistingInstallLocation"
  ${If} $0 != $1
    SetErrorLevel 1
    Abort "$(RegisteredUninstaller)"
  ${EndIf}
  !insertmacro CheckProgramFolder Remove
FunctionEnd

;--------------------------------
; Install
Section "SpaceClarity" SecApp
  SectionIn RO
  Call CheckRegistration
  ${If} $ExistingInstallLocation != ""
    GetFullPathName $0 "$INSTDIR"
    GetFullPathName $1 "$ExistingInstallLocation"
    ${If} $0 != $1
      SetErrorLevel 1
      Abort "$(RegisteredFolder)"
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
    Abort "$(InitFailed)"
  ${EndIf}
  SetOverwrite on
  File "/oname=${EXE_NAME}" "${APP_EXE}"
  !insertmacro ResourceFiles InstallResource
  ; Replacing a file keeps its permissions, and a new file takes whatever
  ; its folder passes on. Give every installed file its own protected
  ; permissions, then check them, before anything points at it.
  !insertmacro CheckProgramFolder Confirm
  SetOutPath "$INSTDIR"
  ClearErrors
  Call CreateAppShortcuts
  Call WriteArpEntries
  ; A new installation without the desktop option records that Setup made
  ; no desktop shortcut. The option's own section records it otherwise.
  ${If} $ExistingInstallLocation == ""
    WriteRegDWORD HKLM "${UNINST_KEY}" "ShortcutDesktop" 0
  ${EndIf}
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "$(RegisterFailed)"
  ${EndIf}
SectionEnd

; A new installation offers the shared shortcut by default, unless a shortcut
; with the same name already opens something else. An update keeps it only
; while Setup's record says Setup made it and it still opens this program,
; so a declined, removed or retargeted shortcut stays as the user left it.
Section "$(DesktopOption)" SecDesktop
  StrCpy $0 "$DESKTOP\${PRODUCT_NAME}.lnk"
  StrCpy $1 1
  ${If} $ExistingInstallLocation != ""
    ClearErrors
    ReadRegDWORD $1 HKLM "${UNINST_KEY}" "ShortcutDesktop"
    ${If} ${Errors}
      ; Versions before 0.15.0 kept no record. The shortcut they made opens
      ; this program, which is checked below.
      StrCpy $1 1
    ${EndIf}
    ${IfNot} ${FileExists} "$0"
      StrCpy $1 0
    ${EndIf}
  ${EndIf}
  ${If} $1 = 1
  ${AndIf} ${FileExists} "$0"
    Push $0
    Push "$INSTDIR\${EXE_NAME}"
    Call OwnShortcut
    Pop $1
  ${EndIf}
  ${If} $1 = 1
    ClearErrors
    CreateShortCut "$0" "$INSTDIR\${EXE_NAME}" "" "$INSTDIR\${EXE_NAME}" 0
    ${If} ${Errors}
      SetErrorLevel 1
      Abort "$(ShortcutFailed)"
    ${EndIf}
  ${EndIf}
  WriteRegDWORD HKLM "${UNINST_KEY}" "ShortcutDesktop" $1
SectionEnd

; Remove only commands pointing at this installation. Never load an offline
; profile or edit the approval settings maintained by Windows Explorer.
Function un.RemoveStartupEntries
  StrCpy $0 0
  ${Do}
    EnumRegKey $1 HKU "" $0
    ${If} $1 == ""
      ${ExitDo}
    ${EndIf}
    IntOp $0 $0 + 1
    StrCpy $2 $1 9
    ${If} $2 != "S-1-5-21-"
    ${AndIf} $2 != "S-1-12-1-"
      ${Continue}
    ${EndIf}
    StrCpy $2 $1 8 -8
    ${If} $2 == "_Classes"
      ${Continue}
    ${EndIf}
    StrCpy $3 "$1\Software\Microsoft\Windows\CurrentVersion\Run"
    ClearErrors
    ReadRegStr $2 HKU "$3" "SpaceClarity"
    ${IfNot} ${Errors}
    ${AndIf} $2 == '"$INSTDIR\${EXE_NAME}" --background'
      DeleteRegValue HKU "$3" "SpaceClarity"
    ${EndIf}
  ${Loop}
FunctionEnd

;--------------------------------
; Uninstall
Section "Uninstall"
  ; The confirmation page may have been open for a while. Check the
  ; registration and that the app isn't running just before removing files.
  Call un.CheckRegistration
  !insertmacro CheckProgramFolder Remove
  Call un.RemoveInstallArtifacts
  Call un.RemoveShortcuts
  Call un.RemoveStartupEntries
  Call un.RemoveUninstaller
  !insertmacro SetNativeRegistryView
  Call un.RemoveRegistration
SectionEnd
