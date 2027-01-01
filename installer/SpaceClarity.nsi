; SPDX-License-Identifier: GPL-3.0-only
; SpaceClarity Windows x64 setup, maintenance and removal.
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
!getdllversion /Packed "${APP_EXE}" APP_FILE_
!insertmacro RequireBuildInput "${SETUP_GUARD}"
!insertmacro RequireBuildInput "${RESOURCE_DIR}\LICENSE"
!insertmacro RequireBuildInput "${INSTALLER_ICON}"
!insertmacro RequireBuildInput "${HEADER_BITMAP}"
!insertmacro RequireBuildInput "${WELCOME_BITMAP}"

Name "${PRODUCT_NAME} ${APP_VERSION}"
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


!ifndef PAYLOAD_HASHES
  !error "Missing file digests. Run installer\build.ps1."
!endif
!ifndef PAYLOAD_HASHES_2
  !error "Missing file digests. Run installer\build.ps1."
!endif
!ifndef PAYLOAD_BYTES
  !error "Missing payload size."
!endif
SetCompressorDictSize 32
CRCCheck force
BrandingText "SpaceClarity   /   ${APP_VERSION}     "
!include StrFunc.nsh
${StrTok}
Var ExistingInstallLocation
Var ExistingDisplayVersion
Var SetupMode
Var DirError
Var DirDetail
Var GuardMode
Var RegisteredLocation
Var RegisteredVersion
Var written
Var unchanged
Var skippedLinks
Var auditReport
Var auditNames
!define MUI_ICON "${INSTALLER_ICON}"
!define MUI_UNICON "${INSTALLER_ICON}"
!define MUI_ABORTWARNING
!define MUI_UNABORTWARNING
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_BGCOLOR "FFFFFF"
!define MUI_TEXTCOLOR "17383A"
!define MUI_INSTFILESPAGE_COLORS "17383A F3FAF8"
!include nsDialogs.nsh
!include WinMessages.nsh
ShowInstDetails show
ShowUninstDetails show

Var installed
Var detected
Var action
Var actionTitle
Var commandCheck
Var liveStatus
Var liveResult
Var scanResult
Var scanStatus
Var diskText
Var diskOk
Var requiredMB
Var sizeMB
Var tempMB
Var freeMB
Var welcomeTitle
Var welcomeText
Var unknownVersion
Var progressTitle
Var progressText
Var windowMode

Caption "SpaceClarity ${APP_VERSION} $windowMode"
UninstallCaption "$(RemoveTitle)"
Var resultTitle
Var summaryText
Var receipts
Var btn
Var detailsBox
Var stateLabel
Var rMain
Var rCheck
Var rLinks
Var rRemove
Var titleFont
Var eligible
Var instructions
Var canOpen

!define MUI_WELCOMEPAGE_TITLE "$welcomeTitle"
!define MUI_WELCOMEPAGE_TEXT "$welcomeText"
!insertmacro MUI_PAGE_WELCOME
Page custom operations chooseOperation
Page custom readiness requireReady
Page custom profileInfo
Page custom review confirmOperation
!define MUI_PAGE_HEADER_TEXT "$progressTitle"
!define MUI_PAGE_HEADER_SUBTEXT "$progressText"
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "$resultTitle"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "$(ReviewNext)"
!define MUI_INSTFILESPAGE_ABORTHEADER_TEXT "$(Stopped)"
!define MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT "$(SeeDetails)"
!insertmacro MUI_PAGE_INSTFILES
!ifdef MUI_INSTFILESPAGE_ABORTHEADER_TEXT
 !undef MUI_INSTFILESPAGE_ABORTHEADER_TEXT
!endif
!ifdef MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT
 !undef MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT
!endif
Page custom results
!define MUI_FINISHPAGE_TITLE "$resultTitle"
!define MUI_FINISHPAGE_TEXT "$summaryText"
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "$(OpenOption)"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_FINISHPAGE_RUN_FUNCTION openSpaceClarity
!define MUI_PAGE_CUSTOMFUNCTION_SHOW finishOptions
!insertmacro MUI_PAGE_FINISH
!define MUI_WELCOMEPAGE_TITLE "$(RemoveTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(RemoveWelcome)$\r$\n$\r$\n$(DataKept)"
!insertmacro MUI_UNPAGE_WELCOME
UninstPage custom un.readiness un.requireReady
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(KeepReports)"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "$(RemovedTitle)"
!define MUI_FINISHPAGE_TEXT "$(DataKept)$\r$\n$\r$\n$(RemovedInfo)"
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "Vietnamese"
!insertmacro MUI_LANGUAGE "SimpChinese"
!include /CHARSET=UTF8 "setup-languages.nsh"

;--------------------------------

; The Modern UI page host (1018) is 300 x 140 dialog units.
; Keep the last 8 units clear of the footer, including on the uninstall page.
!macro panel
 nsDialogs::Create 1018
 Pop $0
 ${If} $0 == error
   MessageBox MB_ICONSTOP "$(DialogError)" /SD IDOK
   SetErrorLevel 1
   Quit
 ${EndIf}
!macroend

!macro caption y title
 ${NSD_CreateLabel} 0 ${y}u 100% 15u "${title}"
 Pop $stateLabel
 SendMessage $stateLabel ${WM_SETFONT} $titleFont 1
 SetCtlColors $stateLabel 08776D transparent
!macroend

!macro text y height title
 ${NSD_CreateLabel} 0 ${y}u 100% ${height}u "${title}"
 Pop $0
!macroend

!macro report y height
 nsDialogs::CreateControl EDIT "${DEFAULT_STYLES}|${WS_TABSTOP}|${WS_VSCROLL}|${ES_MULTILINE}|${ES_READONLY}|${ES_AUTOVSCROLL}" "${WS_EX_CLIENTEDGE}" 0 ${y}u 100% ${height}u ""
 Pop $detailsBox
 SetCtlColors $detailsBox 17383A F3FAF8
!macroend

!macro nextText value
 GetDlgItem $btn $HWNDPARENT 1
 ${NSD_SetText} $btn "${value}"
!macroend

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

; The guard returns numeric reasons. Only the optional path or Windows
; session number comes from the helper. All prose uses the Setup language.
!macro FolderGuard prefix
Function ${prefix}CheckProgramFolder
  StrCpy $DirError ""
  StrCpy $DirDetail ""
  StrCpy $liveStatus 1
  System::Call 'kernel32::SetEnvironmentVariableW(w "SPACECLARITY_SETUP_DEST", w "$INSTDIR") i.r0'
  ${If} $0 == 0
    StrCpy $DirError "$(FolderCheckFailed)"
    Return
  ${EndIf}
  nsExec::ExecToStack '"$PLUGINSDIR\setup-guard.exe" $GuardMode'
  Pop $0
  Pop $DirDetail
  System::Call 'kernel32::SetEnvironmentVariableW(w "SPACECLARITY_SETUP_DEST", p 0)'
  ${If} $0 == "0"
    StrCpy $liveStatus 0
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
    ${Case} 30
      StrCpy $DirError "$(Interrupted)"
      ${Break}
    ${Case} 31
      StrCpy $DirError "$(VerifyFailed)"
      ${Break}
    ${Case} 32
      StrCpy $DirError "$(TransactionFailed)"
      ${Break}
    ${Case} 33
      StrCpy $DirError "$(OpenFailed)"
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
  ${If} $GuardMode == "Preview"
  ${OrIf} $GuardMode == "Replace"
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
  ${If} $DirDetail != ""
  ${AndIf} $0 != 18
    StrCpy $DirError "$DirError$\r$\n$\r$\n$DirDetail"
  ${EndIf}
FunctionEnd
!macroend
!insertmacro FolderGuard ""
!insertmacro FolderGuard "un."

!macro ExtractGuard
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "/oname=setup-guard.exe" "${SETUP_GUARD}"
!macroend

; The recorded destination is authoritative on updates. New installations always
; use the native Program Files folder, regardless of a command-line /D switch.
Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(NeedWindows)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  !insertmacro RequireAdministrator
  Call TakeSetupLock
  SetShellVarContext all
  Call SetDefaultInstallDir
  Call ResolveInstallDir
  Call DetermineSetupMode
  CreateFont $titleFont "Segoe UI" 10 650
  StrCpy $canOpen 0
  StrCpy $eligible 0
  StrCpy $commandCheck 0
  StrCpy $unknownVersion 0
  StrCpy $installed $ExistingDisplayVersion
  StrCpy $detected "$(NotInstalled)"
  StrCpy $action "deploy"
  StrCpy $actionTitle "$(InstallTitle)"
  StrCpy $windowMode "$(SetupCaption)"
  StrCpy $welcomeTitle "$(InstallTitle)"
  StrCpy $welcomeText "SpaceClarity ${APP_VERSION}   /   Windows x64$\r$\n$\r$\n$(InstallWelcome)"
  ; Check both the registration and the executable. A missing executable
  ; does not turn an update into a new installation.
  ${If} $ExistingInstallLocation != ""
    StrCpy $detected "$(InstalledLabel)   ·   $installed"
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\${EXE_NAME}"
    ClearErrors
    GetDLLVersion "$INSTDIR\${EXE_NAME}" $0 $1
    ${If} ${Errors}
      ; A damaged program has no version to read. Go by the registration, so
      ; repair still works, and ask only when there is neither.
      ${If} $RegisteredVersion == ""
        StrCpy $unknownVersion 1
      ${EndIf}
    ${Else}
      IntOp $2 $0 >> 16
      IntOp $3 $0 & 0xFFFF
      IntOp $4 $1 >> 16
      StrCpy $5 "$2.$3.$4"
      ${VersionCompare} "$5" "${APP_VERSION}" $6
      ${If} $6 == 1
        MessageBox MB_ICONSTOP "$(NewerInstalled)" /SD IDOK
        SetErrorLevel 1
        Abort
      ${EndIf}
      ${If} $RegisteredVersion == ""
        StrCpy $installed $5
        StrCpy $detected "$(InstalledLabel)   ·   $installed"
        ${If} $6 == 2
          StrCpy $SetupMode "update"
        ${Else}
          StrCpy $SetupMode "recover"
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $SetupMode == "update"
    StrCpy $action "update"
    StrCpy $actionTitle "$(UpdateTitle)"
    StrCpy $windowMode "$(UpdateCaption)"
    StrCpy $welcomeTitle "$(UpdateTitle)"
    StrCpy $welcomeText "$(InstalledLabel)   $installed$\r$\n$(NewVersion)   ${APP_VERSION}$\r$\n$\r$\n$(UpdateWelcome)$\r$\n$\r$\n$(CloseFirst)"
  ${ElseIf} $SetupMode == "reinstall"
    StrCpy $eligible 1
    StrCpy $windowMode "$(MaintenanceCaption)"
    StrCpy $actionTitle "$(RepairTitle)"
    StrCpy $welcomeTitle "$(MaintainTitle)"
    StrCpy $welcomeText "SpaceClarity $installed$\r$\n$\r$\n$(MaintainWelcome)$\r$\n$\r$\n$(DataKept)"
  ${ElseIf} $SetupMode == "recover"
    StrCpy $actionTitle "$(RepairTitle)"
    StrCpy $welcomeTitle "$(RepairTitle)"
    StrCpy $welcomeText "$(RepairInfo)$\r$\n$\r$\n$(CloseFirst)"
  ${EndIf}
  ${If} $unknownVersion == 1
    StrCpy $welcomeText "$welcomeText$\r$\n$\r$\n$(UnknownText)"
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} "$0" "/VERIFY" $1
  ${IfNot} ${Errors}
    StrCpy $commandCheck 1
    StrCpy $windowMode "$(VerifyCaption)"
    StrCpy $action "check"
    StrCpy $actionTitle "$(CheckTitle)"
    StrCpy $welcomeTitle "$(VerifyTitle)"
    StrCpy $welcomeText "$(CheckInfo)"
  ${EndIf}
  ClearErrors
  ${GetOptions} "$0" "/RESTORELINKS" $1
  ${IfNot} ${Errors}
    ${If} $commandCheck != 0
      SetErrorLevel 1
      Abort
    ${EndIf}
    StrCpy $commandCheck 1
    StrCpy $windowMode "$(MaintenanceCaption)"
    StrCpy $action "links"
    StrCpy $actionTitle "$(LinksTitle)"
    StrCpy $welcomeTitle "$(LinksTitle)"
    StrCpy $welcomeText "$(LinksInfo)"
  ${EndIf}
  ${If} $commandCheck == 1
  ${AndIf} $eligible != 1
    MessageBox MB_ICONSTOP "$(NotMatching)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  System::Int64Op ${PAYLOAD_BYTES} + 1048575
  Pop $0
  System::Int64Op $0 / 1048576
  Pop $sizeMB
  IntOp $requiredMB $sizeMB + 4
  IntOp $tempMB $sizeMB + 4
  ; A string holds ${NSIS_MAX_STRLEN} characters, fewer than all digests have.
  StrCpy $0 "${PAYLOAD_HASHES}"
  System::Call 'kernel32::SetEnvironmentVariableW(w "SPACECLARITY_HASHES", w r0) i.r1'
  ${If} $1 != 0
    StrCpy $0 "${PAYLOAD_HASHES_2}"
    System::Call 'kernel32::SetEnvironmentVariableW(w "SPACECLARITY_HASHES_2", w r0) i.r1'
  ${EndIf}
  ${If} $1 == 0
    SetErrorLevel 1
    Abort "$(VerifyFailed)"
  ${EndIf}
  !insertmacro ExtractGuard
  ; The check, restore and repair paths all use the same reference.
  ; Only the private NSIS staging directory is written during verification.
  ClearErrors
  CreateDirectory "$PLUGINSDIR\payload"
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "$(InitFailed)"
  ${EndIf}
  ClearErrors
  WriteUninstaller "$PLUGINSDIR\payload\uninstall.exe"
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "$(InitFailed)"
  ${EndIf}
FunctionEnd

Function operations
 ${If} $eligible != 1
 ${OrIf} $commandCheck == 1
   Abort
 ${EndIf}
 !insertmacro MUI_HEADER_TEXT "$(MaintainTitle)" "$(ChooseAction)"
 !insertmacro panel
 !insertmacro caption 0 "$(InstalledLabel)   ·   $installed"
 ${NSD_CreateRadioButton} 0 17u 100% 12u "$(RepairOption)"
 Pop $rMain
 !insertmacro text 30 12 "       $(RepairNote)"
 ${NSD_CreateRadioButton} 0 47u 100% 12u "$(CheckOption)"
 Pop $rCheck
 !insertmacro text 60 12 "       $(CheckNote)"
 ${NSD_CreateRadioButton} 0 77u 100% 12u "$(LinksOption)"
 Pop $rLinks
 !insertmacro text 90 12 "       $(LinksNote)"
 ${NSD_CreateRadioButton} 0 107u 100% 12u "$(RemoveOption)"
 Pop $rRemove
 !insertmacro text 120 12 "       $(RemoveNote)"
 ${Switch} $action
   ${Case} "check"
     ${NSD_Check} $rCheck
     ${Break}
   ${Case} "links"
     ${NSD_Check} $rLinks
     ${Break}
   ${Case} "remove"
     ${NSD_Check} $rRemove
     ${Break}
   ${Default}
     ${NSD_Check} $rMain
 ${EndSwitch}
 nsDialogs::Show
FunctionEnd

Function chooseOperation
 StrCpy $action "deploy"
 StrCpy $actionTitle "$(RepairTitle)"
 ${NSD_GetState} $rCheck $0
 ${If} $0 == ${BST_CHECKED}
   StrCpy $action "check"
   StrCpy $actionTitle "$(CheckTitle)"
 ${EndIf}
 ${NSD_GetState} $rLinks $0
 ${If} $0 == ${BST_CHECKED}
   StrCpy $action "links"
   StrCpy $actionTitle "$(LinksTitle)"
 ${EndIf}
 ${NSD_GetState} $rRemove $0
 ${If} $0 == ${BST_CHECKED}
   StrCpy $action "remove"
   StrCpy $actionTitle "$(RemoveTitle)"
 ${EndIf}
FunctionEnd

; Work with 64-bit byte counters, even when the system drive is larger than 2 TiB.
Function diskSpace
 StrCpy $diskOk 0
 StrCpy $diskText "$(SpaceUnknown)"
 ${GetRoot} "$INSTDIR" $3
 System::Call 'kernel32::GetDiskFreeSpaceExW(w "$3\", *l .r1, p 0, p 0)i.r0'
 StrCmp $0 0 done
 System::Int64Op $1 / 1048576
 Pop $freeMB
 System::Call 'kernel32::GetDiskFreeSpaceExW(w "$PLUGINSDIR", *l .r1, p 0, p 0)i.r0'
 StrCmp $0 0 done
 System::Int64Op $1 / 1048576
 Pop $2
 ${GetRoot} "$PLUGINSDIR" $4
 ${If} $3 == $4
   IntOp $5 $requiredMB + $tempMB
   StrCpy $diskText "$3   $freeMB MiB $(FreeLabel)   /   $5 MiB $(NeededLabel)"
   ${If} $freeMB L< $5
     Return
   ${EndIf}
 ${Else}
   StrCpy $diskText "$3   $freeMB MiB $(FreeLabel), $requiredMB MiB $(NeededLabel).   $4   $2 MiB $(FreeLabel), $tempMB MiB $(NeededLabel)."
   ${If} $freeMB L< $requiredMB
   ${OrIf} $2 L< $tempMB
     Return
   ${EndIf}
 ${EndIf}
 StrCpy $diskOk 1
 done:
FunctionEnd


Function ReadAudit
  StrCpy $GuardMode "Audit"
  Call CheckProgramFolder
  ${If} $liveStatus != 0
    StrCpy $liveResult $DirError
    Return
  ${EndIf}
  StrCpy $auditReport $DirDetail
  ${StrTok} $0 $auditReport "|" "0" "0"
  ${StrTok} $1 $auditReport "|" "1" "0"
  ${StrTok} $2 $auditReport "|" "2" "0"
  ${StrTok} $3 $auditReport "|" "3" "0"
  ${StrTok} $auditNames $auditReport "|" "4" "0"
  StrCpy $scanStatus 4
  StrCpy $scanResult "$(ReportOk)  $0   /   $(ReportGone)  $1   /   $(ReportBad)  $2   /   $(ReportUnreadable)  $3"
  ${If} "$1|$2|$3" == "0|0|0"
    StrCpy $scanStatus 0
  ${Else}
    StrCpy $scanResult "$scanResult$\r$\n$auditNames"
  ${EndIf}
FunctionEnd

; Preview and Audit never create a folder. A second check under the setup
; lock protects both silent operation and a wizard left open for a long time.
Function inspect
  StrCpy $liveStatus 0
  StrCpy $scanStatus 0
  StrCpy $scanResult ""
  StrCpy $liveResult "$(Ready)"
  StrCpy $diskText "$(NoWrites)"
  ${If} $action != "check"
    ${If} $action == "remove"
      StrCpy $GuardMode "Remove"
    ${ElseIf} $RegisteredLocation == ""
      StrCpy $GuardMode "Verify"
    ${Else}
      StrCpy $GuardMode "Preview"
    ${EndIf}
    Call CheckProgramFolder
    ${If} $liveStatus != 0
      StrCpy $liveResult $DirError
      StrCpy $diskText "$(RetryHint)"
      Return
    ${EndIf}
  ${EndIf}
  ${If} $action == "deploy"
  ${OrIf} $action == "update"
    Call diskSpace
    ${If} $diskOk != 1
      StrCpy $liveStatus 1
      StrCpy $liveResult "$(NeedsSpace)"
      Return
    ${EndIf}
  ${EndIf}
  ${If} $eligible == 1
  ${AndIf} $action != "remove"
    Call ReadAudit
    ${If} $liveStatus == 0
    ${AndIf} $scanStatus != 0
    ${AndIf} $action == "links"
      StrCpy $liveStatus 1
      StrCpy $liveResult "$(RepairFirst)"
    ${EndIf}
  ${EndIf}
FunctionEnd

Function updateChecks
 GetDlgItem $btn $HWNDPARENT 1
 EnableWindow $btn 0
 ${NSD_SetText} $stateLabel "$(Checking)"
 System::Call 'user32::UpdateWindow(p $stateLabel)'
 Call inspect
 ${If} $liveStatus != 0
   ${NSD_SetText} $stateLabel "$(ActionNeeded)"
   SetCtlColors $stateLabel B5352B transparent
 ${Else}
   EnableWindow $btn 1
   ${If} $scanStatus == 4
     ${NSD_SetText} $stateLabel "$(Differences)"
     SetCtlColors $stateLabel 915A08 transparent
   ${Else}
     ${NSD_SetText} $stateLabel "$(Passed)"
     SetCtlColors $stateLabel 08776D transparent
   ${EndIf}
 ${EndIf}
 ${NSD_SetText} $detailsBox "$liveResult$\r$\n$diskText$\r$\n$scanResult"
FunctionEnd

Function retryChecks
 Pop $0
 Call updateChecks
FunctionEnd

Function copyDetails
 Pop $0
 SendMessage $detailsBox ${EM_SETSEL} 0 -1
 SendMessage $detailsBox ${WM_COPY} 0 0
 SendMessage $detailsBox ${EM_SETSEL} 0 0
FunctionEnd

Function readiness
 ${If} $action == "update"
   !insertmacro MUI_HEADER_TEXT "$(UpdateTitle)" "$(SystemChecks)   /   ${APP_VERSION}"
 ${Else}
   !insertmacro MUI_HEADER_TEXT "$(SystemChecks)" "$actionTitle   /   Windows x64"
 ${EndIf}
 !insertmacro panel
 !insertmacro caption 0 "$(Checking)"
 !insertmacro report 18 72
 ${NSD_CreateButton} 0 96u 138u 17u "$(Retry)"
 Pop $0
 ${NSD_OnClick} $0 retryChecks
 ${NSD_CreateButton} 145u 96u 138u 17u "$(Copy)"
 Pop $0
 ${NSD_OnClick} $0 copyDetails
 !insertmacro text 120 12 "$(GoBack)"
 Call updateChecks
 nsDialogs::Show
FunctionEnd

Function requireReady
 ${If} $liveStatus != 0
   Abort
 ${EndIf}
FunctionEnd


Function profileInfo
  ${If} $SetupMode != "install"
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "$(DataTitle)" "$(DataSubtitle)"
  !insertmacro panel
  !insertmacro caption 0 "$(StartTitle)"
  !insertmacro text 16 28 "$(StartInfo)"
  !insertmacro caption 46 "$(ProgramFolder)"
  !insertmacro text 62 18 "$INSTDIR"
  !insertmacro caption 81 "$(PersonalFiles)"
  !insertmacro text 97 21 "$(PersonalNote)"
  !insertmacro text 120 13 "$(UninstallKeeps)"
  nsDialogs::Show
FunctionEnd

Function review
  ${If} $action == "update"
    !insertmacro MUI_HEADER_TEXT "$(UpdateTitle)" "$(ConfirmVersion)"
  ${Else}
    !insertmacro MUI_HEADER_TEXT "$(ReviewTitle)" "$actionTitle"
  ${EndIf}
  !insertmacro panel
  !insertmacro caption 0 "$actionTitle"
  !insertmacro text 16 22 "$detected$\r$\n$(Package)   ·   ${APP_VERSION}   /   Windows x64"
  !insertmacro caption 41 "$(ProgramFolder)"
  !insertmacro text 57 19 "$INSTDIR"
  !insertmacro caption 78 "$(Changes)"
  StrCpy $progressText "$(PleaseWait)"
  ${Switch} $action
    ${Case} "update"
      StrCpy $instructions "$(UpdateInfo)"
      StrCpy $progressTitle "$(Updating)"
      !insertmacro nextText "$(UpdateButton)"
      ${Break}
    ${Case} "check"
      StrCpy $instructions "$(CheckInfo)"
      StrCpy $progressTitle "$(Verifying)"
      !insertmacro nextText "$(VerifyButton)"
      ${Break}
    ${Case} "links"
      StrCpy $instructions "$(LinksInfo)"
      StrCpy $progressTitle "$(Restoring)"
      !insertmacro nextText "$(RestoreButton)"
      ${Break}
    ${Case} "remove"
      StrCpy $instructions "$(RemoveInfo)"
      StrCpy $progressTitle "$(Removing)"
      !insertmacro nextText "$(RemoveButton)"
      ${Break}
    ${Default}
      ${If} $eligible == 1
      ${OrIf} $SetupMode == "recover"
        StrCpy $instructions "$(RepairInfo)"
        StrCpy $progressTitle "$(Repairing)"
        !insertmacro nextText "$(RepairButton)"
      ${Else}
        StrCpy $instructions "$(InstallInfo)   ($sizeMB MiB)"
        StrCpy $progressTitle "$(Installing)"
        !insertmacro nextText "$(InstallButton)"
      ${EndIf}
  ${EndSwitch}
  !insertmacro text 94 38 "$instructions"
  nsDialogs::Show
FunctionEnd

Function confirmOperation
  ${If} $action == "remove"
    MessageBox MB_YESNO|MB_DEFBUTTON2|MB_ICONQUESTION "$(RemoveConfirm)" /SD IDNO IDYES confirmed
    Abort
  ${ElseIf} $unknownVersion == 1
  ${AndIf} $action != "check"
  ${AndIf} $action != "links"
    MessageBox MB_YESNO|MB_DEFBUTTON2|MB_ICONEXCLAMATION "$(UnknownConfirm)" /SD IDNO IDYES confirmed
    Abort
  ${EndIf}
  confirmed:
FunctionEnd

Function results
 !insertmacro MUI_HEADER_TEXT "$resultTitle" "$(ReportTitle)"
 !insertmacro panel
 !insertmacro caption 0 "$actionTitle"
 !insertmacro report 17 92
 ${NSD_SetText} $detailsBox "SpaceClarity ${APP_VERSION}  ·  Windows x64$\r$\n$actionTitle$\r$\n$INSTDIR$\r$\n$scanResult$\r$\n$receipts"
 ${NSD_CreateButton} 0 115u 138u 17u "$(Copy)"
 Pop $0
 ${NSD_OnClick} $0 copyDetails
 nsDialogs::Show
FunctionEnd

Function finishOptions
 ${If} $canOpen != 1
   ShowWindow $mui.FinishPage.Run ${SW_HIDE}
   GetDlgItem $btn $HWNDPARENT 1
   ${NSD_SetFocus} $btn
 ${EndIf}
FunctionEnd


; Finish asks the standard desktop to open the verified application.
Function openSpaceClarity
  ${If} ${Silent}
  ${OrIf} $canOpen != 1
    Return
  ${EndIf}
  StrCpy $canOpen 0
  ReadRegStr $0 HKLM "${UNINST_KEY}" "InstallLocation"
  ReadRegStr $1 HKLM "${UNINST_KEY}" "DisplayVersion"
  ${If} $0 == "$INSTDIR"
  ${AndIf} $1 == "${PRODUCT_VERSION}"
    StrCpy $GuardMode "Open"
    Call CheckProgramFolder
    ${If} $liveStatus == 0
      Return
    ${EndIf}
  ${EndIf}
  MessageBox MB_ICONEXCLAMATION|MB_OK "$(OpenFailed)"
FunctionEnd

; Protect shortcuts that have changed target or were never ours.
!macro Shortcut path target record icon
  StrCpy $0 "${path}"
  StrCpy $1 1
  ${If} ${FileExists} "$0"
    ClearErrors
    ReadRegDWORD $1 HKLM "${UNINST_KEY}" "${record}"
    ${If} ${Errors}
      StrCpy $1 0
      ${If} $ExistingInstallLocation != ""
      ${OrIf} $SetupMode == "recover"
      ${OrIf} $SetupMode == "update"
        StrCpy $1 1
      ${EndIf}
    ${EndIf}
    ${If} $1 == 1
      Push "$0"
      Push "${target}"
      Call OwnShortcut
      Pop $1
    ${EndIf}
  ${EndIf}
  ClearErrors
  ${If} $1 == 1
    CreateShortCut "$0" "${target}" "" "${icon}" 0
    ${If} ${Errors}
      SetErrorLevel 1
      Abort "$(ShortcutFailed)"
    ${EndIf}
  ${Else}
    StrCpy $skippedLinks 1
  ${EndIf}
  WriteRegDWORD HKLM "${UNINST_KEY}" "${record}" $1
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "$(RegisterFailed)"
  ${EndIf}
!macroend

Function CreateAppShortcuts
  DetailPrint "$(MakingLinks)"
  StrCpy $skippedLinks 0
  ClearErrors
  SetOutPath "$INSTDIR"
  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "$(ShortcutFailed)"
  ${EndIf}
  !insertmacro Shortcut "$DESKTOP\SpaceClarity.lnk" "$INSTDIR\${EXE_NAME}" "ShortcutDesktop" "$INSTDIR\${EXE_NAME}"
  !insertmacro Shortcut "$SMPROGRAMS\SpaceClarity\SpaceClarity.lnk" "$INSTDIR\${EXE_NAME}" "ShortcutStartMenu" "$INSTDIR\${EXE_NAME}"
  !insertmacro Shortcut "$SMPROGRAMS\SpaceClarity\SpaceClarity Help.lnk" "$INSTDIR\SpaceClarity-Help.html" "ShortcutHelp" "$INSTDIR\${EXE_NAME}"
  !insertmacro Shortcut "$SMPROGRAMS\SpaceClarity\Uninstall SpaceClarity.lnk" "$INSTDIR\uninstall.exe" "ShortcutUninstall" "$INSTDIR\uninstall.exe"
  ${If} $skippedLinks == 1
    StrCpy $receipts "$receipts$\r$\n$(Conflict)"
  ${Else}
    StrCpy $receipts "$receipts$\r$\n$(LinksReceipt)"
  ${EndIf}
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
  !insertmacro ${action} "Languages" "de.axn2"
  !insertmacro ${action} "Languages" "es.axn2"
  !insertmacro ${action} "Languages" "ja.axn2"
  !insertmacro ${action} "Languages" "ko.axn2"
  !insertmacro ${action} "Languages" "tr.axn2"
  !insertmacro ${action} "Languages" "SpaceClarity-Translation-Guide.html"
!macroend

!macro InstallResource subdir filename
  SetOutPath "$PLUGINSDIR\payload\${subdir}"
  File "${RESOURCE_DIR}\${subdir}\${filename}"
!macroend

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

!macro Removal prefix
Function ${prefix}RemoveInstallArtifacts
  !insertmacro RemoveResource "." "${EXE_NAME}"
  !insertmacro ResourceFiles RemoveResource
FunctionEnd

; The uninstaller goes last of the files, so anything left before this
; point can still be removed by running it again. A copy that runs in place
; can't remove itself; Windows removes it at the next restart, and Setup
; replaces it if SpaceClarity is installed again first.
Function ${prefix}RemoveUninstaller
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
Function ${prefix}RemoveRegistration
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
Function ${prefix}RemoveShortcut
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
    Call ${prefix}OwnShortcut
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

Function ${prefix}RemoveShortcuts
  Push "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  Push "$INSTDIR\${EXE_NAME}"
  Push "ShortcutStartMenu"
  Call ${prefix}RemoveShortcut
  Push "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall ${PRODUCT_NAME}.lnk"
  Push "$INSTDIR\uninstall.exe"
  Push "ShortcutUninstall"
  Call ${prefix}RemoveShortcut
  Push "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME} Help.lnk"
  Push "$INSTDIR\SpaceClarity-Help.html"
  Push "ShortcutHelp"
  Call ${prefix}RemoveShortcut
  ; Only an empty folder is removed.
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
  Push "$DESKTOP\${PRODUCT_NAME}.lnk"
  Push "$INSTDIR\${EXE_NAME}"
  Push "ShortcutDesktop"
  Call ${prefix}RemoveShortcut
FunctionEnd

;--------------------------------

; Remove only commands pointing at this installation. Never load an offline
; profile or edit the approval settings maintained by Windows Explorer.
Function ${prefix}RemoveStartupEntries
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


Function ${prefix}RemoveProduct
  SetOutPath "$PLUGINSDIR"
  Call ${prefix}CheckRemovalVersion
  ; A Setup that was interrupted may have left copies of the same files.
  StrCpy $GuardMode "Discard"
  Call ${prefix}CheckProgramFolder
  ${If} $liveStatus != 0
    MessageBox MB_ICONSTOP "$DirError" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  Call ${prefix}RemoveInstallArtifacts
  Call ${prefix}RemoveShortcuts
  Call ${prefix}RemoveStartupEntries
  Call ${prefix}RemoveUninstaller
  !insertmacro SetNativeRegistryView
  Call ${prefix}RemoveRegistration
FunctionEnd
!macroend
!insertmacro Removal ""
!insertmacro Removal "un."


Section "SpaceClarity" SecApp
  SectionIn RO
  StrCpy $canOpen 0
  StrCpy $receipts ""
  DetailPrint "$(CheckState)"
  Call CheckRegistration
  ${If} $unknownVersion == 1
  ${AndIf} $action != "check"
  ${AndIf} ${Silent}
    SetErrorLevel 1
    Abort "$(UnknownText)"
  ${EndIf}
  Call inspect
  ${If} $liveStatus != 0
    DetailPrint "$liveResult $diskText"
    MessageBox MB_ICONSTOP "$liveResult$\r$\n$diskText" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  SetErrorLevel 0
  ${If} $action == "check"
    DetailPrint "$scanResult"
    StrCpy $receipts "$(NoChanges)"
    ${If} $scanStatus == 0
      StrCpy $resultTitle "$(VerifyOK)"
      StrCpy $summaryText "$(VerifySummary)$\r$\n$\r$\n$receipts"
    ${Else}
      StrCpy $resultTitle "$(Differences)"
      StrCpy $summaryText "$(MismatchSummary)$\r$\n$\r$\n$receipts"
      SetErrorLevel 4
    ${EndIf}
    Goto finished
  ${EndIf}
  ${If} $action == "remove"
    DetailPrint "$(Removing)"
    Call CheckRegistration
    Call RemoveProduct
    StrCpy $resultTitle "$(RemovedTitle)"
    StrCpy $receipts "$(RemovedReceipt)"
    StrCpy $summaryText "$(DataKept)$\r$\n$\r$\n$(RemovedInfo)"
    Goto finished
  ${EndIf}
  ${If} $action == "links"
    Call CheckRegistration
    Call CreateAppShortcuts
    ${If} $skippedLinks == 1
      StrCpy $resultTitle "$(LinksTitle)"
    ${Else}
      StrCpy $resultTitle "$(LinksDone)"
    ${EndIf}
    StrCpy $summaryText "$(LinksSummary)$\r$\n$\r$\n$(DataKept)"
    Goto finished
  ${EndIf}

  DetailPrint "$(Unpack)"
  SetOverwrite on
  SetOutPath "$PLUGINSDIR\payload"
  File "/oname=${EXE_NAME}" "${APP_EXE}"
  !insertmacro ResourceFiles InstallResource
  SetOutPath "$PLUGINSDIR"
  DetailPrint "$(Applying)"
  Call CheckRegistration
  ${If} $RegisteredLocation == ""
    StrCpy $GuardMode "Deploy"
  ${Else}
    StrCpy $GuardMode "Replace"
  ${EndIf}
  Call CheckProgramFolder
  ${If} $liveStatus != 0
    MessageBox MB_ICONSTOP "$DirError" /SD IDOK
    SetErrorLevel 1
    Abort "$DirError"
  ${EndIf}
  StrCpy $auditReport $DirDetail
  ${StrTok} $written $auditReport "|" "0" "0"
  ${StrTok} $unchanged $auditReport "|" "1" "0"
  Call ReadAudit
  ${If} $liveStatus != 0
  ${OrIf} $scanStatus != 0
    MessageBox MB_ICONSTOP "$(VerifyFailed)$\r$\n$scanResult" /SD IDOK
    SetErrorLevel 1
    Abort "$(VerifyFailed)"
  ${EndIf}
  StrCpy $scanResult "$(ReportWritten)  $written   /   $(ReportUnchanged)  $unchanged$\r$\n$scanResult"
  DetailPrint "$scanResult"
  DetailPrint "$(Registering)"
  Call CheckRegistration
  ClearErrors
  Call WriteArpEntries
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "$(RegisterFailed)"
  ${EndIf}
  StrCpy $receipts "$(Registered)"
  Call CreateAppShortcuts
  StrCpy $canOpen 1
  ${If} $action == "update"
    StrCpy $resultTitle "$(UpdatedTitle)"
    StrCpy $receipts "$installed -> ${APP_VERSION}$\r$\n$receipts"
    StrCpy $summaryText "$(ReadyNow)$\r$\n$\r$\n$(DataKept)"
  ${ElseIf} $eligible == 1
  ${OrIf} $SetupMode == "recover"
    StrCpy $resultTitle "$(RepairDone)"
    StrCpy $summaryText "$(RepairSummary)$\r$\n$\r$\n$(DataKept)"
  ${Else}
    StrCpy $resultTitle "$(InstalledTitle)"
    StrCpy $summaryText "$(ReadyNow)$\r$\n$\r$\n$(FirstUse)"
  ${EndIf}
  finished:
  ${If} $skippedLinks == 1
    StrCpy $summaryText "$summaryText$\r$\n$\r$\n$(Conflict)"
  ${EndIf}
  DetailPrint "$receipts"
SectionEnd

; Refuse a stale removal request when Windows can read the version.
; A missing or damaged application must still be removable.
!macro CheckRemovalVersion prefix
Function ${prefix}CheckRemovalVersion
  ClearErrors
  GetDLLVersion "$INSTDIR\${EXE_NAME}" $0 $1
  IfErrors done
  IntCmpU $0 ${APP_FILE_HIGH} low changed changed
  low:
  IntCmpU $1 ${APP_FILE_LOW} done changed changed
  changed:
  MessageBox MB_ICONSTOP "$(NotMatching)" /SD IDOK
  SetErrorLevel 1
  Quit
  done:
  ClearErrors
FunctionEnd
!macroend
!insertmacro CheckRemovalVersion ""
!insertmacro CheckRemovalVersion "un."

Function un.onInit
  !insertmacro RequireAdministrator
  Call un.TakeSetupLock
  SetShellVarContext all
  !insertmacro SetNativeRegistryView
  ReadRegStr $RegisteredLocation HKLM "${UNINST_KEY}" "InstallLocation"
  ReadRegStr $RegisteredVersion HKLM "${UNINST_KEY}" "DisplayVersion"
  ${If} $RegisteredLocation == ""
    MessageBox MB_ICONSTOP "$(MissingRegistration)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  GetFullPathName $0 "$INSTDIR"
  GetFullPathName $1 "$RegisteredLocation"
  ${If} $0 != $1
  ${OrIf} $RegisteredVersion != "${PRODUCT_VERSION}"
    MessageBox MB_ICONSTOP "$(RegisteredUninstaller)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  Call un.CheckRemovalVersion
  CreateFont $titleFont "Segoe UI" 10 650
  !insertmacro ExtractGuard
FunctionEnd

Function un.inspect
  StrCpy $GuardMode "Remove"
  Call un.CheckProgramFolder
  StrCpy $liveResult $DirError
  ${If} $liveStatus == 0
    StrCpy $liveResult "$(Ready)"
  ${EndIf}
FunctionEnd

Function un.populate
 Call un.inspect
 ${NSD_SetText} $detailsBox "$liveResult$\r$\n$INSTDIR"
 GetDlgItem $btn $HWNDPARENT 1
 ${If} $liveStatus == 0
   EnableWindow $btn 1
 ${Else}
   EnableWindow $btn 0
 ${EndIf}
FunctionEnd

Function un.retry
 Pop $0
 Call un.populate
FunctionEnd

Function un.readiness
 !insertmacro MUI_HEADER_TEXT "$(BeforeRemoval)" "$(CloseFirst)"
 !insertmacro panel
 !insertmacro caption 0 "$(ProgramFolder)"
 !insertmacro report 17 43
 !insertmacro caption 65 "$(KeptTitle)"
 !insertmacro text 81 29 "$(KeptInfo)"
 ${NSD_CreateButton} 0 115u 138u 17u "$(Retry)"
 Pop $0
 ${NSD_OnClick} $0 un.retry
 Call un.populate
 nsDialogs::Show
FunctionEnd

Function un.requireReady
 ${If} $liveStatus != 0
   Abort
 ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.CheckRegistration
  Call un.inspect
  ${If} $liveStatus != 0
    MessageBox MB_ICONSTOP "$(RemoveCheckFailed)$\r$\n$liveResult" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  DetailPrint "$(Removing)"
  Call un.RemoveProduct
  SetErrorLevel 0
SectionEnd
