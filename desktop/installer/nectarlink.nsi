; SPDX-License-Identifier: GPL-3.0-or-later
; Additional permission: LICENSES/APP-STORE-EXCEPTION.md
;
; The NectarLink installer for Windows (built by scripts/package.ps1).
;
; Two ways to run it:
;
; - Opened by the user: no NSIS pages. It unpacks the app to a temporary
;   folder and runs it there, as "Nectarlink Setup.exe" with --setup, which
;   draws NectarLink's own setup window (desktop/app/src/setup.rs). That
;   window runs this installer again, elevated, as below.
; - With /S (that window, or the app's updater): installs into Program Files
;   for every user of the PC, without a window. /PROGRESS=<file> writes each
;   step to the file; /RUN opens the app afterwards. Without administrator
;   rights it asks for them (UAC) and carries on elevated.
;
;   The update task runs it twice: with /UNPACK it only puts the new files in
;   "new" in the install folder, while the app runs, for it to try them
;   (desktop/app/src/updater/trial.rs). Without, it goes on from there. If the
;   trial fails, /DISCARD removes them. /UNPACK ends with 4 when the folder has
;   to be made new first (RenewInstallDir), which it can't be under the app, and so
;   does /DISCARD.
;
; The setup window can pick another folder (#102): /D=<folder> (last, as
; NSIS wants) and /ADMINONLY=1 when only administrators can change the
; folders above it. Updates go to the folder of the last install. The app's
; update task runs it as SYSTEM, and installing runs the old copy to close
; it, so that only happens where nobody else can swap the files: the default
; folder, or one above which only administrators can change anything.
; Elsewhere updates ask for permission instead. Every other folder, also one
; below Program Files, is locked like Program Files.
;
; With /S /ONLYME it installs for the account that runs it and nobody else, without
; administrator rights (#901): into %LOCALAPPDATA%\Programs\Nectarlink, with
; everything it notes under HKEY_CURRENT_USER (desktop/update/src/win/scope.rs).
; There's no task, firewall rule, thumbnail provider or shared folder then: the app
; starts the updater itself, and what needs an administrator says so in the app. A
; silent setup without any switch updates such a copy too, when the PC has no other.
; Both kinds can be on one PC, and neither touches the other's files, notes or running
; copies. /EVERYONE, without /S, has the window offer the other kind first.
;
; Installing for everyone lets it allow the app through Windows Firewall:
; otherwise Windows asks on first use, and people often say no.
;
; The uninstaller (uninstall.exe) is always silent. Windows Settings runs
; the app's own uninstall window (--remove), which runs uninstall.exe
; elevated and then removes the user's data.
;
; Defines passed in: VERSION (numbers only, e.g. 0.0.1), BUILD (the file
; version's fourth number: a nightly's number, 999 for a release), DISPLAY_VERSION
; (e.g. 0.0.1-beta.2), ARCH (x64 or arm64), STAGE (the folder with the app
; and its Qt files), UNPACKED_MB (how much that is), UPDATER and
; UPDATER_NAME (the updater and its name in the install folder), OLDEST_OK (the
; oldest version a PC may go back to, .github/scripts/oldest-ok.txt), ICON, OUTFILE.

Unicode true
ManifestDPIAware true
; LZMA makes setup about a third smaller than zlib. Unpacking takes a few
; seconds longer and needs the 32 MB dictionary in memory.
SetCompressor /SOLID lzma
SetCompressorDictSize 32

!include "x64.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "WordFunc.nsh"
!include /CHARSET=UTF8 "languages.nsh"

; APP names the install folder and registry keys; DISPLAY is the name people
; see.
!define APP "Nectarlink"
!define DISPLAY "NectarLink"
!define EXE "nectarlink-desktop.exe"
!define SETUP_EXE "Nectarlink Setup.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"
; Not NectarLink or Nectarlink: Windows names the rules it makes from its
; "allow access" prompt NectarLink, after the app, and netsh may match names
; regardless of case, so replacing a rule by that name could take the
; person's own answers with it (#782).
; Setups before 0.1.6 named it Nectarlink.
!define FIREWALL_RULE "NectarLink phone connections"
; What it notes about a copy for one account, under HKEY_CURRENT_USER. The app keeps other
; things in the key above.
!define MINE_KEY "Software\${APP}\Installed"
!define RUN_ONCE_KEY "Software\Microsoft\Windows\CurrentVersion\RunOnce"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
; Finishes an update that was cut off, and watches a new version, at the next sign-in.
!define SIGN_IN "${DISPLAY} Update"
!define CAPABILITIES_KEY "Software\${APP}\Capabilities"
!define TEL_PROGID "NectarLink.Tel"
!define THUMBPROV_CLSID "{256B36F7-F365-48E4-BF7D-070585F2E415}"
!define SYNC_ROOT_MANAGER_KEY "SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager"
; Unlock with phone's sign-in part, and the camera in both its forms
; (desktop/credprov/src/wire.rs, desktop/app/src/win/vcam.rs, desktop/vcam/src/directshow.rs).
!define CREDENTIAL_PROVIDERS_KEY "SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\Credential Providers"
!define UNLOCK_CLSID "{BC7B4BCF-B24C-4C5B-9E55-CB09E19A8799}"
!define CAMERA_SOURCES_KEY "SOFTWARE\Microsoft\Windows Media Foundation\Platform\FrameServer\Sources"
!define CAMERA_CLSID "{8E6C3B74-5D4A-4B9E-9A12-7C8F1E2D3A40}"
!define VIDEO_INPUT_CATEGORY "{860BB310-5D01-11D0-BD3B-00A0C911CE86}"
!define DIRECTSHOW_CLSID "{483A6120-0ACE-461F-934A-7B0B625AD889}"
!define EVENT_LOG_KEY "SYSTEM\CurrentControlSet\Services\EventLog\Application\NectarLink Unlock"

Name "${DISPLAY}"
OutFile "${OUTFILE}"
; Elevates itself only when it installs (see .onInit).
RequestExecutionLevel user
InstallDir "$PROGRAMFILES64\${APP}"
InstallDirRegKey HKLM "Software\${APP}" "InstallDir"
Icon "${ICON}"
UninstallIcon "${ICON}"
SilentUnInstall silent
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.${BUILD}"
VIAddVersionKey "ProductName" "${DISPLAY}"
VIAddVersionKey "FileDescription" "${DISPLAY} Setup"
VIAddVersionKey "CompanyName" "The NectarLink Authors"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${DISPLAY_VERSION}"

; 1: show NectarLink's own setup window. 0: install now (/S).
Var Interactive
; 1: for this account only (/ONLYME).
Var OnlyMe
; 1 when an account that's signed in has a copy of its own.
Var OwnCopies
; Where each step is written, for the setup window (/PROGRESS=<file>): the
; path, and the open file.
Var ProgressFile
Var Progress
Var AppDir
; Where an earlier copy was installed, if there is one.
Var PreviousDir
; 1 when only administrators can change $INSTDIR and the folders above it.
; 2: they are, but twice an update couldn't put a new folder in place of one
; that had been left open to others (RenewInstallDir), so there's no update
; task until one could.
Var AdminOnly
Var CustomFolder
; 1 when the last setup couldn't do that and this one has to.
Var Renew
; 1 once nobody else can have put anything in $INSTDIR, a link in place of
; update.log say.
Var DirChecked
; There's room only without "previous", in a folder that isn't checked yet.
Var SpaceShort
; 1 when a running copy was asked to quit (SignalCopies).
Var HeardAsk
; setup.busy, open so no second setup starts (0: not taken).
Var SetupLock
; The version that was installed before, if any.
Var FromVersion
; 1 for /UNPACK (see the top of this file).
Var UnpackOnly
; 1 when this version is unpacked in $INSTDIR\new already, by /UNPACK.
Var Unpacked
; This setup put its updater in the folder: it goes again when the update doesn't.
Var NewUpdater
; The version before has none.
Var FirstUpdater

!macro Progress line
  ${If} $Progress != ""
    FileSeek $Progress 0 END
    FileWrite $Progress "${line}$\r$\n"
  ${EndIf}
!macroend

; Opens /PROGRESS's file, which the setup window made: never a new one, and
; only one that starts with the window's own line (setup.rs, PROGRESS_MARK).
; It stays open, so it's the same file to the end.
!define PROGRESS_MARK "nectarlink progress"
!macro OpenProgress
  StrCpy $Progress ""
  ${If} $ProgressFile != ""
    StrCpy $3 $ProgressFile
    ; To read and write, shared with everyone, OPEN_EXISTING, and
    ; SECURITY_SQOS_PRESENT (anonymous).
    System::Call 'kernel32::CreateFileW(w r3, i 0xC0000000, i 7, p 0, i 3, i 0x00100000, p 0) p .r9'
    ${If} $9 != -1
      FileRead $9 $4 64
      ${If} $4 == "${PROGRESS_MARK}$\n"
      ${OrIf} $4 == "${PROGRESS_MARK}$\r$\n"
        StrCpy $Progress $9
      ${Else}
        System::Call 'kernel32::CloseHandle(p r9)'
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!define INSTALL_FOLDER_ERROR "Setup couldn't make that folder safe for NectarLink. Choose another folder."
!define FILES_ERROR "Some of NectarLink's files are in use. Restart your PC and try again."
!define RUNNING_ERROR "Setup is already running. Wait until it's done."
!define SWAP_ERROR "Setup couldn't put NectarLink's files in place. Restart your PC and try again."
!define UNPACK_ERROR "Setup couldn't unpack NectarLink's files. Check the drive and try again."
; What setup needs beside the files themselves, in MB: the last bits of a
; drive are never all to be had.
!define SPARE_MB 50
; With $R2 to $R4 as CheckSpace leaves them. For the progress file, so always
; in English: the setup window puts it in the app's language (setup.rs,
; space_reason), and has to know it by these words.
!define SPACE_ERROR "NectarLink needs $R2 MB of free space on drive $R3, which has $R4 MB. Free up some space and try again."
; desktop/update/src/tasks.rs has these too.
!define UPDATE_TASK "Nectarlink Update"
!define FINISH_TASK "Nectarlink Finish Update"
!define WATCH_TASK "Nectarlink Watch Update"
; Only where a phone may answer administrator prompts (desktop/update/src/prompts.rs).
!define PROMPTS_TASK "Nectarlink Secure Desktop"
!define UNINSTALL_FOLDER_ERROR "Couldn't uninstall NectarLink. Check the installation folder and its permissions."

; Makes $INSTDIR the full path Windows itself opens (GetFullPathNameW), so
; the Program Files check sees the folder that's really used, with no "."
; or ".." in it. A path that's too long, or still holds a ".." folder (a
; \\?\ path keeps them), is refused.
!macro FullInstallPath reason
  ; Through registers: a path can end in a backslash, right before a quote.
  StrCpy $3 $INSTDIR
  System::Call 'kernel32::GetFullPathNameW(w r3, i ${NSIS_MAX_STRLEN}, w .r0, p 0) i .r1'
  StrCpy $2 1
  ${If} $1 > 0
  ${AndIf} $1 < ${NSIS_MAX_STRLEN}
    StrCpy $3 "$0\"
    StrCpy $4 "\..\"
    System::Call 'shlwapi::StrStrW(w r3, w r4) p .r2'
  ${EndIf}
  ${If} $2 != 0
    !insertmacro Progress "error ${reason}"
    SetErrorLevel 2
    Quit
  ${EndIf}
  StrCpy $INSTDIR $0
!macroend

!macro ArchCheck
  ${If} "${ARCH}" == "x64"
    ${IfNot} ${IsNativeAMD64}
      MessageBox MB_ICONSTOP "This copy of ${DISPLAY} is for x64 PCs. Download the ARM64 version for this PC." /SD IDOK
      Abort
    ${EndIf}
  ${ElseIf} "${ARCH}" == "arm64"
    ${IfNot} ${IsNativeARM64}
      MessageBox MB_ICONSTOP "This copy of ${DISPLAY} is for ARM64 PCs. Download the x64 version for this PC." /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
!macroend

; A plain environment for the programs an elevated setup or uninstaller
; starts: Windows' own PowerShell modules, and no .NET debugging settings. The
; scripts set the module folder again, as PowerShell can add others to it.
; Nor may they, or setup, run in the install folder: a folder something runs
; in can't be removed.
!macro PlainEnvironment
  System::Call 'kernel32::SetCurrentDirectoryW(w "$SYSDIR")'
  System::Call 'kernel32::SetEnvironmentVariableW(w "PSModulePath", w "$SYSDIR\WindowsPowerShell\v1.0\Modules")'
  !insertmacro UnsetVariable "PSModuleAnalysisCachePath"
  !insertmacro UnsetVariable "COR_ENABLE_PROFILING"
  !insertmacro UnsetVariable "COR_PROFILER"
  !insertmacro UnsetVariable "COR_PROFILER_PATH"
  !insertmacro UnsetVariable "COR_PROFILER_PATH_32"
  !insertmacro UnsetVariable "COR_PROFILER_PATH_64"
  !insertmacro UnsetVariable "COR_PROFILER_PATH_ARM64"
  !insertmacro UnsetVariable "CORECLR_ENABLE_PROFILING"
  !insertmacro UnsetVariable "CORECLR_PROFILER"
  !insertmacro UnsetVariable "CORECLR_PROFILER_PATH"
  !insertmacro UnsetVariable "CORECLR_PROFILER_PATH_32"
  !insertmacro UnsetVariable "CORECLR_PROFILER_PATH_64"
  !insertmacro UnsetVariable "CORECLR_PROFILER_PATH_ARM64"
  !insertmacro UnsetVariable "APPDOMAIN_MANAGER_ASM"
  !insertmacro UnsetVariable "APPDOMAIN_MANAGER_TYPE"
  !insertmacro UnsetVariable "COMPLUS_InstallRoot"
  !insertmacro UnsetVariable "COMPLUS_Version"
  !insertmacro UnsetVariable "DEVPATH"
!macroend

!macro UnsetVariable name
  System::Call 'kernel32::SetEnvironmentVariableW(w "${name}", p 0)'
!macroend

; $R3: the drive, "C:". $R2: the MB it needs. Leaves what it has in $R4, and
; sets the error flag when that isn't enough. A drive that doesn't say passes.
Function CheckDriveSpace
  ClearErrors
  ${DriveSpace} "$R3\" "/D=F /S=M" $R4
  ${If} ${Errors}
    Return
  ${EndIf}
  ${If} $R4 < $R2
    SetErrors
  ${EndIf}
FunctionEnd

; Whether there's room, before anything is closed or changed: for the new
; files on the drive of $INSTDIR, beside the old ones, and for the same again
; where setup unpacks itself first ($TEMP). Sets the error flag when there
; isn't, with $R2 to $R4 as CheckDriveSpace leaves them.
Function CheckSpace
  ${GetRoot} "$INSTDIR" $R1
  ${GetRoot} "$TEMP" $R3
  IntOp $R2 ${UNPACKED_MB} + ${SPARE_MB}
  ${If} $R1 == $R3
    IntOp $R2 $R2 + ${UNPACKED_MB}
  ${Else}
    Call CheckDriveSpace
    ${If} ${Errors}
      SetErrors
      Return
    ${EndIf}
    StrCpy $R3 $R1
  ${EndIf}
  Call CheckDriveSpace
FunctionEnd

; For this account only: no administrator, and always the same folder.
Function InitOnlyMe
  SetShellVarContext current
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${APP}"
  !insertmacro FullInstallPath "${INSTALL_FOLDER_ERROR}"
  ; Somebody chose that folder for everyone (#102): that copy stays what it is.
  ReadRegStr $0 HKLM "Software\${APP}" "InstallDir"
  ${If} $0 == $INSTDIR
    !insertmacro Progress "error ${INSTALL_FOLDER_ERROR}"
    SetErrorLevel 2
    Quit
  ${EndIf}
  !insertmacro PlainEnvironment
FunctionEnd

; Whether this is a silent setup for this account only: it says so, or it's run without any
; choice (winget) where this account's own copy is the only one. $OnlyMe: 1 when it is.
Function FindOnlyMe
  StrCpy $OnlyMe 0
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/ONLYME" $R1
  ${IfNot} ${Errors}
    StrCpy $OnlyMe 1
    Return
  ${EndIf}
  ReadRegStr $0 HKLM "Software\${APP}" "InstallDir"
  ReadRegStr $1 HKCU "${MINE_KEY}" "InstallDir"
  UserInfo::GetAccountType
  Pop $2
  ${If} $0 == ""
  ${AndIf} $1 != ""
  ${AndIf} ${FileExists} "$1\${EXE}"
  ${AndIf} $2 != "Admin"
  ${AndIf} $INSTDIR == "$PROGRAMFILES64\${APP}"
    StrCpy $OnlyMe 1
  ${EndIf}
  ClearErrors
FunctionEnd

Function .onInit
  !insertmacro ArchCheck
  SetRegView 64
  SetShellVarContext all
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/PROGRESS=" $ProgressFile
  ${If} ${Errors}
    StrCpy $ProgressFile ""
  ${EndIf}
  !insertmacro OpenProgress

  ${If} ${Silent}
    StrCpy $Interactive 0
    Call FindOnlyMe
    ${If} $OnlyMe == 1
      Call InitOnlyMe
      Return
    ${EndIf}
    ${GetParameters} $R0
    ; Without /D (an update): where the last install went. InstallDirRegKey
    ; can't say, as it reads the 32-bit registry before SetRegView.
    ${If} $INSTDIR == "$PROGRAMFILES64\${APP}"
      ReadRegStr $0 HKLM "Software\${APP}" "InstallDir"
      ; An update that was cut off can have left the folder without the app.
      ReadRegDWORD $1 HKLM "Software\${APP}" "Updating"
      ${If} $0 != ""
        ${If} $1 != ""
        ${OrIf} ${FileExists} "$0\${EXE}"
          StrCpy $INSTDIR $0
        ${EndIf}
      ${EndIf}
    ${EndIf}
    !insertmacro FullInstallPath "${INSTALL_FOLDER_ERROR}"
    ; Installing needs administrator rights: ask, and let the elevated copy
    ; do it. (The app's own updater runs as SYSTEM and has them already.)
    ; NSIS takes /D off the command line, so it's passed on again.
    UserInfo::GetAccountType
    Pop $0
    ${If} $0 != "Admin"
      ExecShell "runas" '"$EXEPATH"' "$R0 /D=$INSTDIR" SW_HIDE
      SetErrorLevel 0
      Quit
    ${EndIf}
    !insertmacro PlainEnvironment
  ${Else}
    StrCpy $Interactive 1
    ; This copy and the app it unpacks for its window both go to $TEMP.
    ${GetRoot} "$TEMP" $R3
    IntOp $R2 ${UNPACKED_MB} * 2
    IntOp $R2 $R2 + ${SPARE_MB}
    Call CheckDriveSpace
    ${If} ${Errors}
      MessageBox MB_ICONSTOP "$(SpaceMessage)"
      Abort
    ${EndIf}
    ; No NSIS window: the window is NectarLink's own.
    SetSilent silent
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro PlainEnvironment
  SetRegView 64
  SetShellVarContext all
  ${un.GetParameters} $R0
  ClearErrors
  ${un.GetOptions} $R0 "/PROGRESS=" $ProgressFile
  ${If} ${Errors}
    StrCpy $ProgressFile ""
  ${EndIf}
  !insertmacro OpenProgress
  ; _?= sets $INSTDIR as it's given.
  !insertmacro FullInstallPath "${UNINSTALL_FOLDER_ERROR}"
  ; This account's own copy, and never one that's for everyone, whatever the account noted.
  StrCpy $OnlyMe 0
  ReadRegStr $0 HKLM "Software\${APP}" "InstallDir"
  ReadRegStr $1 HKCU "${MINE_KEY}" "InstallDir"
  ${If} $INSTDIR == $1
  ${AndIf} $INSTDIR != $0
  ${AndIf} $INSTDIR != "$PROGRAMFILES64\${APP}"
    StrCpy $OnlyMe 1
    SetShellVarContext current
    Return
  ${EndIf}
  StrCpy $AdminOnly 0
  ${If} $INSTDIR == "$PROGRAMFILES64\${APP}"
    StrCpy $AdminOnly 1
  ${Else}
    StrCpy $CustomFolder 1
    ReadRegStr $PreviousDir HKLM "Software\${APP}" "InstallDir"
    ${If} $INSTDIR == $PreviousDir
    ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
      ReadRegDWORD $AdminOnly HKLM "Software\${APP}" "AdminOnlyFolder"
      ${If} $AdminOnly != 1
        StrCpy $AdminOnly 0
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

; Asks every running copy, also in other signed-in accounts, to make way: it
; saves, closes its connections and quits, and for an Update comes back by
; itself (desktop/app/src/win/setup_asks.rs, which has the same number of
; events). $HeardAsk: 1 when one was there to hear it.
!macro SignalCopies KIND
  StrCpy $HeardAsk 0
  StrCpy $R1 0
  ${DoWhile} $R1 < 32
    ; EVENT_MODIFY_STATE.
    System::Call 'kernel32::OpenEventW(i 2, i 0, w "Global\NectarLink.${KIND}.$R1") p .R2'
    ${If} $R2 != 0
      System::Call 'kernel32::SetEvent(p R2)'
      System::Call 'kernel32::CloseHandle(p R2)'
      StrCpy $HeardAsk 1
    ${EndIf}
    IntOp $R1 $R1 + 1
  ${Loop}
!macroend

; Has the running copies quit, for KIND, and waits for them, so the files can be
; removed (an update does it in two steps, below). The setup and uninstall windows run
; under other names, so they're left alone.
!macro QuitRunningApp KIND
  !insertmacro SignalCopies "${KIND}"
  !insertmacro WaitForApp
!macroend

; Sets $R1 to 0 when a copy of the app runs, by image name: one that has to make way, when an
; account that's signed in has its own (OwnCopiesFunctions).
!macro LookForApp
  !insertmacro CallHere FindOwnCopies
  ${If} $OwnCopies == 1
    StrCpy $R1 ""
    !insertmacro CallHere CopiesLeft
  ${Else}
    nsExec::Exec '"$SYSDIR\cmd.exe" /d /s /c ""$SYSDIR\tasklist.exe" /FI "IMAGENAME eq ${EXE}" /NH | "$SYSDIR\find.exe" /I "${EXE}""'
    Pop $R1
  ${EndIf}
!macroend

; After SignalCopies, with the new version unpacked: a copy from before 0.1.8
; doesn't hear that, so the new version asks it, as the signed-in user
; (desktop/update/src/older.rs). Nobody is there to do it for the update task.
!macro AskOlderCopies
  ${If} $HeardAsk == 0
    !insertmacro LookForApp
    ${If} $R1 == 0
      !insertmacro RunUpdater '--ask-older --dir "$INSTDIR"'
      ${If} $0 == 0
        StrCpy $HeardAsk 1
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

; Waits for every copy of the app to close, by image name, and ends any
; still open after 5 seconds, or 45 when one was asked: it may first save a
; recording, for up to 30, and quitting takes up to 10.
!macro WaitForApp
  StrCpy $R2 25
  ${If} $HeardAsk == 1
    StrCpy $R2 225
  ${EndIf}
  !insertmacro WaitForAppUpTo $R2
!macroend

; Copies that accounts installed for themselves have the same name and aren't in the way. Only
; when one of those accounts is signed in are the running copies looked at one by one:
; FindOwnCopies says so in $OwnCopies, and CopiesLeft leaves 0 in $R1 while a copy runs that has
; to make way, or 1, as the search by name does. With $R1 at "end" it ends them.
; What HKEY_USERS says is each account's own: it only decides which copies are left alone, and
; never one that runs from $INSTDIR.
!macro OwnCopiesFunctions UN
Function ${UN}FindOwnCopies
  Push $0
  Push $1
  Push $2
  StrCpy $OwnCopies 0
  StrCpy $0 0
  ${Do}
    ClearErrors
    EnumRegKey $1 HKU "" $0
    ${If} ${Errors}
    ${OrIf} $1 == ""
      ${Break}
    ${EndIf}
    ReadRegStr $2 HKU "$1\${MINE_KEY}" "InstallDir"
    ${If} $2 != ""
      StrCpy $OwnCopies 1
      ${Break}
    ${EndIf}
    IntOp $0 $0 + 1
  ${Loop}
  ClearErrors
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; $7: the program a process runs. $8: 1 when that's an account's own copy.
Function ${UN}IsOwnCopy
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $8 0
  StrLen $3 "$INSTDIR\"
  StrCpy $4 $7 $3
  ${If} $4 != "$INSTDIR\"
    StrCpy $0 0
    ${Do}
      ClearErrors
      EnumRegKey $1 HKU "" $0
      ${If} ${Errors}
      ${OrIf} $1 == ""
        ${Break}
      ${EndIf}
      ReadRegStr $2 HKU "$1\${MINE_KEY}" "InstallDir"
      ${If} $2 != ""
        StrLen $3 "$2\"
        StrCpy $4 $7 $3
        ${If} $4 == "$2\"
          StrCpy $8 1
          ${Break}
        ${EndIf}
      ${EndIf}
      IntOp $0 $0 + 1
    ${Loop}
    ClearErrors
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function ${UN}CopiesLeft
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  StrCpy $6 $R1
  StrCpy $R1 1
  ; TH32CS_SNAPPROCESS.
  System::Call 'kernel32::CreateToolhelp32Snapshot(i 2, i 0) p .r0'
  ${If} $0 != -1
    ; PROCESSENTRY32W as a 32-bit program has it: its size first, the process ID third, and the
    ; program's name last.
    System::Call '*(i 556, i 0, i 0, p 0, i 0, i 0, i 0, i 0, i 0, &w260 "") p .r1'
    System::Call 'kernel32::Process32FirstW(p r0, p r1) i .r2'
    ${DoWhile} $2 != 0
      System::Call '*$1(i, i, i .r3, p, i, i, i, i, i, &w260 .r4)'
      ${If} $4 == "${EXE}"
        StrCpy $7 ""
        ; PROCESS_QUERY_LIMITED_INFORMATION.
        System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r3) p .r5'
        ${If} $5 != 0
          System::Call 'kernel32::QueryFullProcessImageNameW(p r5, i 0, w .r7, *i ${NSIS_MAX_STRLEN})'
          System::Call 'kernel32::CloseHandle(p r5)'
        ${EndIf}
        Call ${UN}IsOwnCopy
        ${If} $8 != 1
          StrCpy $R1 0
          ${If} $6 == "end"
            ; PROCESS_TERMINATE.
            System::Call 'kernel32::OpenProcess(i 1, i 0, i r3) p .r5'
            ${If} $5 != 0
              System::Call 'kernel32::TerminateProcess(p r5, i 1)'
              System::Call 'kernel32::CloseHandle(p r5)'
            ${EndIf}
          ${EndIf}
        ${EndIf}
      ${EndIf}
      System::Call 'kernel32::Process32NextW(p r0, p r1) i .r2'
    ${Loop}
    System::Free $1
    System::Call 'kernel32::CloseHandle(p r0)'
  ${EndIf}
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro OwnCopiesFunctions ""
!insertmacro OwnCopiesFunctions "un."

!macro CallHere FUNCTION
  !ifdef __UNINSTALL__
  Call un.${FUNCTION}
  !else
  Call ${FUNCTION}
  !endif
!macroend

; The same for so many turns, of about a quarter of a second each.
!macro WaitForAppUpTo TURNS
  StrCpy $R2 ${TURNS}
  StrCpy $R0 0
  ${Do}
    !insertmacro LookForApp
    ${If} $R1 != 0
      ${Break}
    ${EndIf}
    ${If} $R0 >= $R2
      ; Copies from before 0.1.8, or one that's stuck.
      ${If} $OwnCopies == 1
        StrCpy $R1 "end"
        !insertmacro CallHere CopiesLeft
      ${Else}
        nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM ${EXE}'
      ${EndIf}
      Sleep 500
      ${Break}
    ${EndIf}
    Sleep 200
    IntOp $R0 $R0 + 1
  ${Loop}
!macroend

; Windows' camera service (Frame Server) keeps the webcam's DLL, and the
; runtime it needs, loaded from this folder for as long as it runs, so they
; can't be overwritten or deleted: a silent install would skip them and keep
; the old ones for good. A loaded DLL can still be renamed, so one that can't
; be deleted is moved aside and deleted at the next restart (under its new
; name, so a later install's file isn't); the service keeps its copy until
; then.
!macro MoveAsideInUse FILE
  Delete "$INSTDIR\${FILE}"
  ${If} ${FileExists} "$INSTDIR\${FILE}"
    StrCpy $R2 0
    ${Do}
      IntOp $R2 $R2 + 1
    ${LoopWhile} ${FileExists} "$INSTDIR\${FILE}.$R2.old"
    Rename "$INSTDIR\${FILE}" "$INSTDIR\${FILE}.$R2.old"
    Delete /REBOOTOK "$INSTDIR\${FILE}.$R2.old"
  ${EndIf}
!macroend

; Removes PATH when it's a junction or symbolic link
; (FILE_ATTRIBUTE_REPARSE_POINT), taking away only the link: RMDir without /r
; and Delete never reach what it points to. Folders users can write to may
; hold one, and following it as administrator would act on its target.
!macro RemoveIfLink PATH
  System::Call 'kernel32::GetFileAttributesW(w "${PATH}") i .R9'
  ${If} $R9 != -1
    IntOp $R9 $R9 & 0x400
    ${If} $R9 != 0
      RMDir "${PATH}"
      Delete "${PATH}"
    ${EndIf}
  ${EndIf}
!macroend

; Leaves folder PATH itself (not what's in it, and never through a link) to
; SYSTEM and administrators.
!macro OnlyAdministrators PATH
  nsExec::Exec '"$SYSDIR\icacls.exe" "${PATH}" /L /setowner *S-1-5-32-544'
  Pop $0
  nsExec::Exec '"$SYSDIR\icacls.exe" "${PATH}" /L /reset'
  Pop $0
  nsExec::Exec '"$SYSDIR\icacls.exe" "${PATH}" /L /inheritance:r /grant *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F'
  Pop $0
!macroend

!macro MoveAsideCameraFiles
  ; Moved aside earlier and no longer loaded.
  Delete "$INSTDIR\*.dll.*.old"
  !insertmacro MoveAsideInUse "nectarlink-agent.exe"
  !insertmacro MoveAsideInUse "nectarlink_vcam.dll"
  ; LogonUI keeps the unlock credential provider loaded once it has used it.
  !insertmacro MoveAsideInUse "nectarlink_credprov.dll"
  !insertmacro MoveAsideInUse "nectarlink_shellmenu.dll"
  !insertmacro MoveAsideInUse "nectarlink_thumbprov.dll"
  !insertmacro MoveAsideInUse "vcruntime140.dll"
  !insertmacro MoveAsideInUse "vcruntime140_1.dll"
  !insertmacro MoveAsideInUse "msvcp140.dll"
!macroend

; Makes folder $R1, locked the way Program Files is from its first moment:
; owned by administrators, which SYSTEM and administrators may change and
; everyone else only read. Only ever a new folder. Sets the error flag when
; it can't.
!define LOCKED_FOLDER "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;0x1200a9;;;S-1-15-2-1)"
Function CreateLockedFolder
  StrCpy $3 0
  System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w "${LOCKED_FOLDER}", i 1, *p .r0, p 0) i .r1'
  ${If} $1 != 0
    ; SECURITY_ATTRIBUTES: its size (setup is a 32-bit program), the
    ; descriptor, and no inheriting the handle.
    System::Call '*(i 12, p r0, i 0) p .r2'
    System::Call 'kernel32::CreateDirectoryW(w R1, p r2) i .r3'
    System::Free $2
    System::Call 'kernel32::LocalFree(p r0)'
  ${EndIf}
  ClearErrors
  ${If} $3 == 0
    SetErrors
  ${EndIf}
FunctionEnd

; Removes $INSTDIR if it's empty, waiting a little for whatever looks into it
; (a virus scanner, a window that was just closed). Sets the error flag when
; it's still there.
Function RemoveEmptyInstallDir
  StrCpy $1 0
  ${Do}
    RMDir "$INSTDIR"
    ${IfNot} ${FileExists} "$INSTDIR\*.*"
      ${Break}
    ${EndIf}
    Sleep 200
    IntOp $1 $1 + 1
  ${LoopWhile} $1 < 10
  ClearErrors
  ${If} ${FileExists} "$INSTDIR\*.*"
    SetErrors
  ${EndIf}
FunctionEnd

; Creates a chosen $INSTDIR one folder at a time from the
; first one that exists, each new and locked (CreateLockedFolder) before
; going in, so nobody else can put anything on the way. An empty folder
; that's already there makes way for a new one. Sets the error flag when it
; can't.
Function CreateLockedInstallDir
  ${If} ${FileExists} "$INSTDIR\*.*"
    Call RemoveEmptyInstallDir
    ${If} ${Errors}
      SetErrors
      Return
    ${EndIf}
  ${EndIf}
  StrCpy $R0 "$INSTDIR"
  StrCpy $R2 0
  ${Do}
    ${If} ${FileExists} "$R0\*.*"
      ${Break}
    ${EndIf}
    Push $R0
    IntOp $R2 $R2 + 1
    ${GetParent} "$R0" $R0
    ${If} $R0 == ""
      ${Break}
    ${EndIf}
  ${Loop}
  StrCpy $R3 0
  ${DoWhile} $R2 > 0
    Pop $R1
    IntOp $R2 $R2 - 1
    ${If} $R3 == 0
      Call CreateLockedFolder
      ${If} ${Errors}
        StrCpy $R3 1
      ${EndIf}
    ${EndIf}
  ${Loop}
  ClearErrors
  ${If} $R3 == 1
    SetErrors
  ${EndIf}
FunctionEnd

; Puts a new locked folder in place of $INSTDIR, which holds nothing but DLLs
; moved aside until the next restart (MoveAsideInUse). $R6: 0 when it did, 1
; when the old folder is still in use and stays, 2 when there's none now.
Function RenewInstallDir
  StrCpy $R6 0
  Call RemoveEmptyInstallDir
  ${If} ${Errors}
    ; A loaded DLL can move to another folder of the same drive too.
    StrCpy $R2 0
    ${Do}
      IntOp $R2 $R2 + 1
    ${LoopWhile} ${FileExists} "$INSTDIR.$R2.old"
    StrCpy $R1 "$INSTDIR.$R2.old"
    Call CreateLockedFolder
    ${IfNot} ${Errors}
      FindFirst $R3 $R4 "$INSTDIR\*.old"
      ${DoWhile} $R4 != ""
        Rename "$INSTDIR\$R4" "$R1\$R4"
        Delete /REBOOTOK "$R1\$R4"
        FindNext $R3 $R4
      ${Loop}
      FindClose $R3
      RMDir /REBOOTOK "$R1"
    ${EndIf}
    Call RemoveEmptyInstallDir
    ${If} ${Errors}
      StrCpy $R6 1
      Return
    ${EndIf}
  ${EndIf}
  StrCpy $R1 "$INSTDIR"
  Call CreateLockedFolder
  ${If} ${Errors}
    StrCpy $R6 2
  ${EndIf}
FunctionEnd

; Deletes what earlier updates set aside. What's still in use stays, until the
; next restart when WHEN says so.
!macro DeleteSetAside WHEN
  FindFirst $R3 $R4 "$INSTDIR\*.old"
  ${DoWhile} $R4 != ""
    ${If} ${FileExists} "$INSTDIR\$R4\*.*"
      RMDir /r ${WHEN} "$INSTDIR\$R4"
    ${Else}
      Delete ${WHEN} "$INSTDIR\$R4"
    ${EndIf}
    FindNext $R3 $R4
  ${Loop}
  FindClose $R3
!macroend

; Has the drive of $INSTDIR write what it still only has in memory: after a
; power cut a file renamed into place could otherwise be there and empty.
Function FlushDrive
  ${GetRoot} "$INSTDIR" $R1
  System::Call 'kernel32::CreateFileW(w "\\.\$R1", i 0x40000000, i 3, p 0, i 3, i 0, p 0) p .r1'
  ${If} $1 != -1
    System::Call 'kernel32::FlushFileBuffers(p r1)'
    System::Call 'kernel32::CloseHandle(p r1)'
  ${EndIf}
FunctionEnd

; Adds LINE to update.log. What waits to open the app again after an update
; reads it, and the app says why one didn't install (updater/install.rs).
!macro UpdateLog LINE
  ${If} $DirChecked == 1
    FileOpen $9 "$INSTDIR\update.log" a
    FileSeek $9 0 END
    FileWrite $9 "${LINE}$\r$\n"
    FileClose $9
  ${EndIf}
!macroend

; Windows notes for each app when it last let go of the camera: 0 while it has
; it open. $1: 1 when an app of anyone signed in does. One that crashed can
; stay at 0; then it counts as open, which only means a restart.
!define CAMERA_USE_KEY "Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam"
!macro LookForCameraUse KEY
  StrCpy $R4 0
  ${Do}
    ClearErrors
    EnumRegKey $R5 HKU "${KEY}" $R4
    ${If} ${Errors}
    ${OrIf} $R5 == ""
      ${Break}
    ${EndIf}
    ; HKEY_USERS, RRF_RT_REG_QWORD.
    System::Call 'advapi32::RegGetValueW(p 0x80000003, w "${KEY}\$R5", w "LastUsedTimeStop", i 0x48, p 0, *l .r2, *i 8) i .r3'
    ${If} $3 == 0
    ${AndIf} $2 == 0
      StrCpy $1 1
      ${Break}
    ${EndIf}
    IntOp $R4 $R4 + 1
  ${Loop}
!macroend

Function CameraInUse
  StrCpy $1 0
  StrCpy $R3 0
  ${Do}
    ClearErrors
    EnumRegKey $R6 HKU "" $R3
    ${If} ${Errors}
    ${OrIf} $R6 == ""
      ${Break}
    ${EndIf}
    !insertmacro LookForCameraUse "$R6\${CAMERA_USE_KEY}"
    ${If} $1 == 0
      ; Apps that didn't come from the Store, by their path.
      !insertmacro LookForCameraUse "$R6\${CAMERA_USE_KEY}\NonPackaged"
    ${EndIf}
    ${If} $1 != 0
      ${Break}
    ${EndIf}
    IntOp $R3 $R3 + 1
  ${Loop}
FunctionEnd

; Windows' camera service keeps the webcam's old DLL loaded for as long as it
; runs, so apps would get the old camera until the next restart. With the new
; files in place it's stopped, so it lets go of it: Windows starts it again by
; itself when an app opens a camera. Never while one has a camera open, which
; may be another one in a call.
Function LetCameraServiceGo
  FindFirst $R3 $R4 "$INSTDIR\nectarlink_vcam.dll.*.old"
  FindClose $R3
  ${If} $R4 == ""
    Return
  ${EndIf}
  Call CameraInUse
  ${If} $1 != 0
    !insertmacro UpdateLog "a camera is in use; the webcam is updated at the next restart"
    Return
  ${EndIf}
  nsExec::Exec '"$SYSDIR\sc.exe" stop FrameServer'
  Pop $0
  nsExec::Exec '"$SYSDIR\sc.exe" stop FrameServerMonitor'
  Pop $0
  ; It takes a moment to end. What's still held after 5 seconds goes at the
  ; next restart.
  StrCpy $R5 0
  ${Do}
    Delete "$INSTDIR\nectarlink_vcam.dll.*.old"
    ${IfNot} ${FileExists} "$INSTDIR\nectarlink_vcam.dll.*.old"
    ${OrIf} $R5 >= 20
      ${Break}
    ${EndIf}
    Sleep 250
    IntOp $R5 $R5 + 1
  ${Loop}
FunctionEnd
; How this went, for Settings, problem reports and the daily count
; (desktop/app/src/updater/result.rs, which has the names).
!macro UpdateResult OUTCOME
  ${If} $DirChecked == 1
    FileOpen $9 "$INSTDIR\update-result.json" w
    FileWrite $9 '{"from":"$FromVersion","to":"${DISPLAY_VERSION}","outcome":"${OUTCOME}"}'
    FileClose $9
  ${EndIf}
!macroend

; $Unpacked: whether /UNPACK put this version in "new", all of it. $INSTDIR
; is only for administrators to change by then, and this comes last in it.
Function FindUnpacked
  StrCpy $Unpacked 0
  ${If} ${FileExists} "$INSTDIR\new\${EXE}"
  ${AndIf} ${FileExists} "$INSTDIR\new.version"
    FileOpen $0 "$INSTDIR\new.version" r
    FileRead $0 $1
    FileClose $0
    ${If} $1 == "${DISPLAY_VERSION}"
      StrCpy $Unpacked 1
    ${EndIf}
  ${EndIf}
  ClearErrors
FunctionEnd

; Runs the updater that comes with this setup, for the steps that need more
; than NSIS (desktop/update/src/installed.rs). $0: its exit code, "error" when
; it didn't start. Its copy for this is where nobody else can change it, also
; where the install folder's parents aren't.
!macro RunUpdater ARGUMENTS
  InitPluginsDir
  File "/oname=$PLUGINSDIR\updater.exe" "${UPDATER}"
  nsExec::Exec '"$PLUGINSDIR\updater.exe" ${ARGUMENTS}'
  Pop $0
!macroend

; After RunUpdater for the files: stops setup when it didn't do it (installed.rs,
; UNDONE and STUCK), and says a file was in use only when one was.
!macro StopUnlessInPlace
  ${If} $0 == 3
  ${OrIf} $0 == 4
    !insertmacro StopFailedSetup "${FILES_ERROR}" "some files were in use" "in_use"
  ${ElseIf} $0 != 0
    ; Counting it takes $0.
    StrCpy $R8 $0
    !insertmacro StopFailedSetup "${SWAP_ERROR}" "the updater ended with $R8" "other"
  ${EndIf}
!macroend

; Setup stops here, with a whole version in place: says why, and opens that
; when it was asked to open the new one.
!define FAILED_CHECK "the folder didn't pass its check"
!macro StopSetup REASON LOG OUTCOME
  !insertmacro Progress "error ${REASON}"
  ; Before the log: whoever waits for its last line reads this next.
  !insertmacro UpdateResult "${OUTCOME}"
  !insertmacro UpdateLog "setup stopped: ${LOG}"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/RUN" $R1
  ${IfNot} ${Errors}
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
    Call OpenApp
  ${EndIf}
  SetErrorLevel 2
  Quit
!macroend

; StopSetup for an update that failed, and may fail the same way each time.
!macro StopFailedSetup REASON LOG OUTCOME
  Call CountFailedUpdate
  !insertmacro StopSetup "${REASON}" "${LOG}" "${OUTCOME}"
!macroend

; The installed folder didn't pass its check, so update.log may be a link to
; another file: that one goes and a new one is made, never written through. The
; app waits closed until it's there, up to 10 minutes. Not in a folder that
; isn't the installed one: nothing in it changes.
; The number at the end makes it another text than the last time, or the app
; wouldn't see that there's something new (updater/prompt.rs).
Function LogFailedCheck
  ${If} $INSTDIR != $PreviousDir
    Return
  ${EndIf}
  Delete "$INSTDIR\update.log"
  ; GENERIC_WRITE, CREATE_NEW, FILE_FLAG_OPEN_REPARSE_POINT.
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\update.log", i 0x40000000, i 0, p 0, i 1, i 0x00200000, p 0) p .r9'
  ${If} $9 != -1
    System::Call 'kernel32::GetTickCount() i .r0'
    FileWrite $9 "setup stopped: ${FAILED_CHECK} ($0)$\r$\n"
    FileClose $9
  ${EndIf}
FunctionEnd

; Keeps a file in the shared downloads folder that only administrators can
; change or delete. Windows turns only an empty folder into a junction, and
; users may add files to this one. A new one each time, under a new name,
; before the last one goes: a file already there may be someone else's.
!define KEPT_FILE "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;BU)"
Function KeepUpdatesFolder
  StrCpy $3 -1
  System::Call 'ole32::CoCreateGuid(g .r4)'
  System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w "${KEPT_FILE}", i 1, *p .r0, p 0) i .r1'
  ${If} $1 != 0
    System::Call '*(i 12, p r0, i 0) p .r2'
    ; CREATE_NEW: never a file that's already there.
    System::Call 'kernel32::CreateFileW(w "$APPDATA\${APP}\updates\keep.$4", i 0, i 7, p r2, i 1, i 0, p 0) p .r3'
    System::Free $2
    System::Call 'kernel32::LocalFree(p r0)'
  ${EndIf}
  ${If} $3 != -1
    System::Call 'kernel32::CloseHandle(p r3)'
    FindFirst $5 $6 "$APPDATA\${APP}\updates\keep.*"
    ${DoWhile} $6 != ""
      ${If} $6 != "keep.$4"
        Delete "$APPDATA\${APP}\updates\$6"
      ${EndIf}
      FindNext $5 $6
    ${Loop}
    FindClose $5
  ${EndIf}
  ClearErrors
FunctionEnd

; $1: 1 when the version installed now is one from before 0.1.8, else 0.
Function UpdatesOldVersion
  StrCpy $1 0
  ReadRegStr $0 HKLM "${UNINSTALL_KEY}" "DisplayVersion"
  ${If} $0 == ""
    Return
  ${EndIf}
  ; Without "-nightly.3".
  ${WordFind} "$0" "-" "+1" $0
  ${VersionCompare} "$0" "0.1.8" $1
  ${If} $1 == 2 ; The second one is newer.
    StrCpy $1 1
  ${Else}
    StrCpy $1 0
  ${EndIf}
FunctionEnd

; 0.1.7 and older keep no note of an update that failed: with too little free
; space they'd close for it and open again about every minute while nobody is
; at the PC. So they install none by themselves for now: they, and the task,
; go by this file (updater/channel.rs, legacy_auto_file). "Update" still works,
; with an administrator. HELD_OFF is what this writes; an "off" somebody chose
; has no line end, and stays.
!define AUTO_FILE "$APPDATA\${APP}\update-auto"
!define HELD_OFF "off$\r$\n"
Function HoldAutoUpdates
  ; An account's own copy was never one of those, and that file is for the others.
  ${If} $OnlyMe == 1
    Return
  ${EndIf}
  Call UpdatesOldVersion
  ${If} $1 != 1
    Return
  ${EndIf}
  !insertmacro RemoveIfLink "$APPDATA\${APP}"
  ClearErrors
  FileOpen $3 "${AUTO_FILE}" r
  ${IfNot} ${Errors}
    FileRead $3 $4 16
    FileClose $3
    StrCpy $4 $4 3
    ${If} $4 == "off"
      Return
    ${EndIf}
    Delete "${AUTO_FILE}"
  ${EndIf}
  ; The note first: without it the file would stay for good.
  WriteRegDWORD HKLM "Software\${APP}" "AutoUpdatesHeld" 1
  CreateDirectory "$APPDATA\${APP}"
  ; GENERIC_WRITE, CREATE_NEW, FILE_FLAG_OPEN_REPARSE_POINT: users may add files
  ; here, so never one that's there already, nor through a link.
  System::Call 'kernel32::CreateFileW(w "${AUTO_FILE}", i 0x40000000, i 0, p 0, i 1, i 0x00200000, p 0) p .r3'
  ${If} $3 != -1
    FileWrite $3 "${HELD_OFF}"
    FileClose $3
  ${EndIf}
FunctionEnd

; The same for any other reason that stays, such as a virus scanner that takes
; one of the new files each time. It may also pass, so not before the third
; time. FailedUpdates goes once an update is in its place. A setup for another
; folder than the installed one is no update.
Function CountFailedUpdate
  ${If} $OnlyMe == 1
    Return
  ${EndIf}
  ${If} $INSTDIR != $PreviousDir
    Return
  ${EndIf}
  Call UpdatesOldVersion
  ${If} $1 != 1
    Return
  ${EndIf}
  ReadRegDWORD $0 HKLM "Software\${APP}" "FailedUpdates"
  IntOp $0 $0 + 1
  WriteRegDWORD HKLM "Software\${APP}" "FailedUpdates" $0
  ${If} $0 >= 3
    Call HoldAutoUpdates
  ${EndIf}
FunctionEnd

; There was room this time.
Function ReleaseAutoUpdates
  ${If} $OnlyMe == 1
    Return
  ${EndIf}
  ReadRegDWORD $0 HKLM "Software\${APP}" "AutoUpdatesHeld"
  ${If} $0 == 1
    ClearErrors
    FileOpen $3 "${AUTO_FILE}" r
    ${IfNot} ${Errors}
      FileRead $3 $4 16
      FileClose $3
      ${If} $4 == "${HELD_OFF}"
        Delete "${AUTO_FILE}"
      ${EndIf}
    ${EndIf}
    DeleteRegValue HKLM "Software\${APP}" "AutoUpdatesHeld"
  ${EndIf}
FunctionEnd

; The tasks for updates (desktop/update/src/tasks.rs has their definitions). Setup
; registers them once: they run updater\nectarlink-updater.exe, whichever version's
; that is, so a later update finds them as they should be and leaves them alone. The
; updater itself never does: a program that registers tasks for itself looks like
; malware to a virus scanner, and Defender said so of 0.1.8-nightly.10. By hand
; ($Progress) they're made again, in case somebody changed them.
; Raise the number whenever a definition changes.
!define TASKS_LEVEL 1
Var TasksThere
!macro FindTask NAME
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Query /TN "${NAME}"'
  Pop $0
  ${If} $0 != 0
    StrCpy $TasksThere 0
  ${EndIf}
!macroend
Function FindTasks
  StrCpy $TasksThere 0
  ReadRegStr $0 HKLM "Software\${APP}" "TasksFor"
  ${If} $0 == "${TASKS_LEVEL} $INSTDIR"
  ${AndIf} $Progress == ""
    StrCpy $TasksThere 1
    !insertmacro FindTask "${UPDATE_TASK}"
    !insertmacro FindTask "${FINISH_TASK}"
    !insertmacro FindTask "${WATCH_TASK}"
  ${EndIf}
FunctionEnd

; Registers the task NAME from FILE, which the updater wrote. $4: 0 when it couldn't.
!macro RegisterTask NAME FILE
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Create /TN "${NAME}" /XML "$PLUGINSDIR\${FILE}" /F'
  Pop $0
  ${If} $0 != 0
    StrCpy $4 0
  ${EndIf}
!macroend

; The one that finishes an update that was cut off, before the first file moves. The
; others, which need the new version, come at the end.
Function RegisterFinishTask
  ${If} $AdminOnly == 1
    Call FindTasks
    ${If} $TasksThere != 1
      DeleteRegValue HKLM "Software\${APP}" "TasksFor"
      !insertmacro RunUpdater '--task-files --dir "$INSTDIR" --to "$PLUGINSDIR"'
      !insertmacro RegisterTask "${FINISH_TASK}" "finish.xml"
    ${EndIf}
  ${EndIf}
FunctionEnd

; The update didn't go in, and the version that stays doesn't know this updater.
Function DropFirstUpdater
  nsExec::Exec '"$SYSDIR\schtasks.exe" /End /TN "${FINISH_TASK}"'
  Pop $0
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${FINISH_TASK}" /F'
  Pop $0
  StrCpy $1 0
  ${Do}
    Delete "$INSTDIR\updater\nectarlink-updater.exe"
    ${IfNot} ${FileExists} "$INSTDIR\updater\nectarlink-updater.exe"
      ${Break}
    ${EndIf}
    Sleep 200
    IntOp $1 $1 + 1
  ${LoopWhile} $1 < 25
  ClearErrors
FunctionEnd

Function RegisterTasks
  ${If} $AdminOnly != 1
    ; Updates ask for permission in this folder (see the top of this file).
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${UPDATE_TASK}" /F'
    Pop $0
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${FINISH_TASK}" /F'
    Pop $0
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${WATCH_TASK}" /F'
    Pop $0
    DeleteRegValue HKLM "Software\${APP}" "TasksFor"
  ${ElseIf} $TasksThere != 1
    StrCpy $4 1
    !insertmacro RegisterTask "${FINISH_TASK}" "finish.xml"
    !insertmacro RegisterTask "${UPDATE_TASK}" "update.xml"
    !insertmacro RegisterTask "${WATCH_TASK}" "watch.xml"
    ${If} $4 == 1
      WriteRegStr HKLM "Software\${APP}" "TasksFor" "${TASKS_LEVEL} $INSTDIR"
    ${EndIf}
  ${EndIf}
FunctionEnd

; Has this account's own copy quit, for WHY (Update or Quit), and waits for that. The updater does
; it: the app only listens to its own account then, and nobody else's copy is asked or ended.
!macro QuitOwnCopy WHY
  !insertmacro RunUpdater '--only-me --make-way --dir "$INSTDIR" --for ${WHY}'
!macroend

; An install for this account only, up to where the files are unpacked: what the section does for
; everyone, without anything that's the PC's.
Function PrepareOnlyMe
  ; ES_CONTINUOUS | ES_SYSTEM_REQUIRED.
  System::Call 'kernel32::SetThreadExecutionState(i 0x80000001)'
  Call OnlySetup
  ReadRegStr $PreviousDir HKCU "${MINE_KEY}" "InstallDir"
  ReadRegStr $FromVersion HKCU "${UNINSTALL_KEY}" "DisplayVersion"
  ReadRegDWORD $R7 HKCU "${MINE_KEY}" "Updating"
  ${If} $PreviousDir != ""
  ${AndIf} $R7 == ""
  ${AndIfNot} ${FileExists} "$PreviousDir\${EXE}"
    StrCpy $PreviousDir ""
  ${EndIf}
  ; Nobody else can put anything here.
  StrCpy $DirChecked 1
  ; The app starts the updater, so updates don't ask.
  StrCpy $AdminOnly 1
  ${GetParameters} $R0
  StrCpy $UnpackOnly 0
  ClearErrors
  ${GetOptions} $R0 "/UNPACK" $R1
  ${IfNot} ${Errors}
    StrCpy $UnpackOnly 1
  ${EndIf}
  Call FindUnpacked
  ${If} $Unpacked == 1
  ${OrIf} $R7 != ""
    ClearErrors
  ${Else}
    ClearErrors
    Call CheckSpace
    ${If} ${Errors} ; Which clears the flag.
      ${If} ${FileExists} "$INSTDIR\previous\*.*"
        RMDir /r "$INSTDIR\previous"
        ClearErrors
        Call CheckSpace
      ${Else}
        SetErrors
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} ${Errors}
    !insertmacro StopSetup "${SPACE_ERROR}" "not enough free space" "no_space"
  ${EndIf}
  ReadRegDWORD $R7 HKCU "${MINE_KEY}" "Updating"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/DISCARD" $R1
  ${IfNot} ${Errors}
    Delete "$INSTDIR\new.version"
    ${If} $R7 == ""
      RMDir /r "$INSTDIR\new"
    ${EndIf}
    SetErrorLevel 0
    Quit
  ${EndIf}
  ${If} $UnpackOnly == 1
    ${If} $R7 != ""
      ; An update that was cut off has to be finished first, without the app.
      SetErrorLevel 4
      Quit
    ${EndIf}
  ${Else}
    !insertmacro Progress "step closing"
    !insertmacro QuitOwnCopy "Update"
  ${EndIf}
  !insertmacro Progress "step files"
  Delete "$INSTDIR\new.version"
  ${If} $R7 != ""
    !insertmacro RunUpdater '--only-me --finish --dir "$INSTDIR"'
    !insertmacro StopUnlessInPlace
    StrCpy $Unpacked 0
    RMDir /r "$INSTDIR\new"
    ClearErrors
    Call CheckSpace
    ${If} ${Errors}
      !insertmacro StopSetup "${SPACE_ERROR}" "not enough free space" "no_space"
    ${EndIf}
  ${EndIf}
  ${If} $Unpacked != 1
    RMDir /r "$INSTDIR\new"
  ${EndIf}
  !insertmacro DeleteSetAside ""
  StrCpy $AppDir "$INSTDIR\new"
FunctionEnd

; Before the first file moves: whose folder it is, and what goes on with it at the next sign-in
; should setup be cut off. The tasks do that for a copy for everyone.
Function NoteOnlyMe
  WriteRegStr HKCU "${MINE_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${RUN_ONCE_KEY}" "${SIGN_IN}" '"$INSTDIR\updater\nectarlink-updater.exe" --sign-in'
FunctionEnd

; The old files are all back.
Function ForgetOnlyMe
  DeleteRegValue HKCU "${RUN_ONCE_KEY}" "${SIGN_IN}"
  ${If} $PreviousDir == ""
    Delete "$INSTDIR\updater\nectarlink-updater.exe"
    DeleteRegKey HKCU "${MINE_KEY}"
  ${EndIf}
FunctionEnd

; The shortcuts in the Start menu and on the desktop, for everyone or this account
; (SetShellVarContext).
; The desktop shortcut is a choice in the setup window (/DESKTOP=1 or 0).
; Without one (the app's updater), a first install adds it and an update
; keeps it only if it's still there, so a deleted one stays deleted (#102).
Function AddShortcuts
  CreateShortCut "$SMPROGRAMS\${DISPLAY}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0 "" "" "Your phone, on your PC"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/DESKTOP=" $R1
  ${If} ${Errors}
    StrCpy $R1 1
    ${If} $PreviousDir != ""
    ${AndIfNot} ${FileExists} "$DESKTOP\${DISPLAY}.lnk"
      StrCpy $R1 0
    ${EndIf}
  ${EndIf}
  ${If} $R1 == 1
    CreateShortCut "$DESKTOP\${DISPLAY}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0 "" "" "Your phone, on your PC"
  ${Else}
    Delete "$DESKTOP\${DISPLAY}.lnk"
  ${EndIf}
FunctionEnd

; The rest of an install for this account only, with the files in their place. The app adds itself
; to the Share sheet when it starts, as after every update.
Function FinishOnlyMe
  !insertmacro Progress "step updates"
  !insertmacro RunUpdater '--only-me --register --dir "$INSTDIR" --admin-only 1'
  !insertmacro Progress "step shortcuts"
  Call AddShortcuts
  ; Offer NectarLink in the Windows tel: picker without selecting a default.
  WriteRegStr HKCU "Software\Classes\${TEL_PROGID}" "" "${DISPLAY}"
  WriteRegStr HKCU "Software\Classes\${TEL_PROGID}" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\${TEL_PROGID}\DefaultIcon" "" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "Software\Classes\${TEL_PROGID}\shell\open\command" "" '"$INSTDIR\${EXE}" --tel "%1"'
  WriteRegStr HKCU "${CAPABILITIES_KEY}" "ApplicationName" "${DISPLAY}"
  WriteRegStr HKCU "${CAPABILITIES_KEY}" "ApplicationDescription" "Open telephone links in the NectarLink dialer."
  WriteRegStr HKCU "${CAPABILITIES_KEY}\UrlAssociations" "tel" "${TEL_PROGID}"
  WriteRegStr HKCU "Software\RegisteredApplications" "${DISPLAY}" "${CAPABILITIES_KEY}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${DISPLAY}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "The NectarLink Authors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/offhive/nectarlink"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\${EXE}" --remove'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
FunctionEnd

Function OpenApp
  ; Through Explorer, so the app runs as the user and not elevated.
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\${EXE}"'
FunctionEnd

; Validate the whole existing tree before running the app or changing files.
; Don't reset a populated folder to the parent's inherited permissions.
; check-folder.ps1 into $0: 0 when the folder passes, 3 when only entries
; it inherits from the folder above stop it (an older setup left it open), or
; the owner of a folder in it (a setup was cut off before it took them over).
!macro RunFolderCheck mode
  InitPluginsDir
  File /oname=$PLUGINSDIR\check-folder.ps1 "check-folder.ps1"
  System::Call 'kernel32::SetEnvironmentVariableW(w "NECTARLINK_INSTDIR", w "$INSTDIR") i .r0'
  ${If} $0 != 0
    nsExec::Exec '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\check-folder.ps1" -AdminOnly $AdminOnly ${mode}'
    Pop $0
  ${Else}
    StrCpy $0 1
  ${EndIf}
!macroend

; For a folder below a Program Files folder: looks at the folders above it and
; sets $AdminOnly by what they allow. Setups before 0.1.8 took every folder
; there for admin-only and recorded it so, but another program can have left
; its own open. Anywhere else $AdminOnly stays as it is.
!macro CheckBelowProgramFiles
  StrLen $0 "$PROGRAMFILES64\"
  StrCpy $1 "$INSTDIR" $0
  StrLen $0 "$PROGRAMFILES\"
  StrCpy $2 "$INSTDIR" $0
  ${If} $1 == "$PROGRAMFILES64\"
  ${OrIf} $2 == "$PROGRAMFILES\"
    StrCpy $AdminOnly 1
    !insertmacro RunUpdater '--above-is-safe --dir "$INSTDIR"'
    ${If} $0 != 0
      StrCpy $AdminOnly 0
    ${EndIf}
  ${EndIf}
!macroend

; One setup at a time on this PC, from before the first change until this one has ended:
; a second one could empty a folder of the user's own, which it looks through first,
; while the first one fills it. That's before setup.busy can be there, as it's only made
; in a folder that nobody else can change. So this file is where only administrators can
; make one. It goes with this setup, however that ends.
; Setup for one account can't write there, and needn't: it only ever changes that account's own
; folder, always the same one, so its lock is setup.busy in that. The two kinds don't wait for
; each other.
Function OnlySetup
  StrCpy $3 "$PROGRAMFILES64\nectarlink-setup.busy"
  ${If} $OnlyMe == 1
    CreateDirectory "$INSTDIR"
    StrCpy $3 "$INSTDIR\setup.busy"
  ${EndIf}
  StrCpy $2 0
  ${Do}
    ; GENERIC_WRITE, shared with nobody, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE and hidden.
    System::Call 'kernel32::CreateFileW(w r3, i 0x40000000, i 0, p 0, i 2, i 0x04000002, p 0) p .r1 ?e'
    Pop $0
    ; 32: ERROR_SHARING_VIOLATION. For a moment a virus scanner may have it, or a setup
    ; that's just ending (5: ERROR_ACCESS_DENIED).
    ${If} $1 != -1
      ${Break}
    ${EndIf}
    ${If} $0 != 32
    ${AndIf} $0 != 5
      ${Break}
    ${EndIf}
    Sleep 200
    IntOp $2 $2 + 1
  ${LoopWhile} $2 < 15
  ${If} $1 == -1
  ${AndIf} $0 == 32
    ; Said to its own window only: the first one still writes update.log and opens the app.
    !insertmacro Progress "error ${RUNNING_ERROR}"
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

!macro CheckCustomFolder mode reason
  !insertmacro RunFolderCheck "${mode}"
  !if "${mode}" == "-Existing"
    ${If} $0 == 0
    ${AndIf} $Renew != 1
      nsExec::Exec '"$SYSDIR\icacls.exe" "$INSTDIR" /L /inheritance:r /grant:r *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F *S-1-5-32-545:(OI)(CI)RX *S-1-15-2-1:(OI)(CI)RX'
      Pop $0
    ${ElseIf} $0 == 3
    ${OrIf} $0 == 0
      ; Others may have changed what's in it, so nothing in it runs: the app
      ; is asked to quit, or stopped by name, and the folder locked like Program Files. Setup
      ; then deletes everything in it and installs a fresh copy in a new
      ; folder (RenewInstallDir); the uninstaller removes it as it always does. Only ever a folder of our
      ; own (a silent install can be pointed anywhere with /D): anywhere
      ; else nothing is changed or deleted.
      ${GetFileName} "$INSTDIR" $0
      ${If} $0 == "${APP}"
        !ifdef __UNINSTALL__
        !insertmacro SignalCopies "Quit"
        !else
        !insertmacro SignalCopies "Update"
        !endif
        !insertmacro WaitForApp
        nsExec::Exec '"$SYSDIR\icacls.exe" "$INSTDIR" /L /setowner *S-1-5-32-544'
        Pop $0
      ${Else}
        StrCpy $0 1
      ${EndIf}
      ${If} $0 == 0
        nsExec::Exec '"$SYSDIR\icacls.exe" "$INSTDIR" /L /inheritance:r /grant:r *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F *S-1-5-32-545:(OI)(CI)RX *S-1-15-2-1:(OI)(CI)RX'
        Pop $0
      ${EndIf}
      ; Locked: nobody else can add anything now. Then everything in it, once
      ; there's no link in it: /T could follow one.
      ${If} $0 == 0
        !insertmacro RunFolderCheck "-Links"
      ${EndIf}
      ${If} $0 == 0
        nsExec::Exec '"$SYSDIR\icacls.exe" "$INSTDIR" /L /setowner *S-1-5-32-544 /T'
        Pop $0
      ${EndIf}
      ${If} $0 == 0
        nsExec::Exec '"$SYSDIR\icacls.exe" "$INSTDIR\*" /L /reset /T'
        Pop $0
      ${EndIf}
      ; Nothing linked or left open was added before the lock.
      ${If} $0 == 0
        !insertmacro RunFolderCheck "-Existing"
      ${EndIf}
      !ifdef __UNINSTALL__
      ; Nothing in it runs as administrator (--quit, --uninstall), and the
      ; uninstaller's own removal deletes it, finishing what's in use at
      ; the next restart.
      StrCpy $AdminOnly 0
      !else
      ${If} $0 == 0
        !insertmacro MoveAsideCameraFiles
        ; The updater waits for this setup: it can't be deleted, but moved out.
        FindFirst $R3 $R4 "$INSTDIR\updater\*.exe"
        ${DoWhile} $R4 != ""
          Rename "$INSTDIR\updater\$R4" "$INSTDIR\$R4"
          !insertmacro MoveAsideInUse "$R4"
          FindNext $R3 $R4
        ${Loop}
        FindClose $R3
        FindFirst $R3 $R4 "$INSTDIR\*.*"
        ${DoWhile} $R4 != ""
          ${If} $R4 != "."
          ${AndIf} $R4 != ".."
            ${If} ${FileExists} "$INSTDIR\$R4\*.*"
              RMDir /r "$INSTDIR\$R4"
            ${Else}
              Delete "$INSTDIR\$R4"
            ${EndIf}
          ${EndIf}
          FindNext $R3 $R4
        ${Loop}
        FindClose $R3
        ; Only DLLs moved aside until the next restart may stay.
        FindFirst $R3 $R4 "$INSTDIR\*.*"
        ${DoWhile} $R4 != ""
          StrCpy $R5 $R4 "" -4
          ${If} $R4 != "."
          ${AndIf} $R4 != ".."
          ${AndIf} $R5 != ".old"
            StrCpy $0 1
          ${EndIf}
          FindNext $R3 $R4
        ${Loop}
        FindClose $R3
      ${EndIf}
      ${If} $0 == 0
        Call RenewInstallDir
        StrCpy $0 0
        ${If} $R6 == 0
          StrCpy $Renew 0
        ${ElseIf} $R6 == 1
          ; Once is most likely a program still running in it, such as the
          ; helper an older version leaves waiting for this setup. The next
          ; update tries again.
          ${If} $Renew == 1
          ${AndIf} $AdminOnly == 1
            StrCpy $AdminOnly 2
          ${EndIf}
          StrCpy $Renew 1
        ${Else}
          StrCpy $0 1
        ${EndIf}
      ${EndIf}
      !endif
    ${EndIf}
  !endif
  ${If} $0 != 0
    !ifdef __UNINSTALL__
    !insertmacro Progress "error ${reason}"
    SetErrorLevel 2
    Quit
    !else
    Call LogFailedCheck
    !insertmacro StopFailedSetup "${reason}" "${FAILED_CHECK}" "other"
    !endif
  ${EndIf}
!macroend

Section "Install"
  ${If} $Interactive == 1
    InitPluginsDir
    StrCpy $AppDir "$PLUGINSDIR\app"
  ${ElseIf} $OnlyMe == 1
    Call PrepareOnlyMe
  ${Else}
    ; Updates come when nobody uses the PC, which is also when it goes to sleep:
    ; not before setup ends. ES_CONTINUOUS | ES_SYSTEM_REQUIRED.
    System::Call 'kernel32::SetThreadExecutionState(i 0x80000001)'
    Call OnlySetup
    ReadRegStr $PreviousDir HKLM "Software\${APP}" "InstallDir"
    ReadRegStr $FromVersion HKLM "${UNINSTALL_KEY}" "DisplayVersion"
    ReadRegDWORD $R0 HKLM "Software\${APP}" "Updating"
    ${If} $PreviousDir != ""
    ${AndIf} $R0 == ""
    ${AndIfNot} ${FileExists} "$PreviousDir\${EXE}"
      StrCpy $PreviousDir ""
    ${EndIf}
    ${If} $INSTDIR == "$PROGRAMFILES64\${APP}"
      StrCpy $DirChecked 1
    ${EndIf}
    ${GetParameters} $R0
    StrCpy $UnpackOnly 0
    ClearErrors
    ${GetOptions} $R0 "/UNPACK" $R1
    ${IfNot} ${Errors}
      StrCpy $UnpackOnly 1
    ${EndIf}
    Call FindUnpacked
    ; Before anything is closed, changed or deleted. What's unpacked has its room,
    ; and finishing an update that was cut off needs none: it's looked at after that.
    ReadRegDWORD $R0 HKLM "Software\${APP}" "Updating"
    ${If} $Unpacked == 1
    ${OrIf} $R0 != ""
      ClearErrors
    ${Else}
      ClearErrors
      Call CheckSpace
      ${If} ${Errors} ; Which clears the flag.
        ${GetRoot} "$INSTDIR" $R1
        ${If} $DirChecked == 1
        ${AndIf} ${FileExists} "$INSTDIR\previous\*.*"
          ; Rather no way back to the version before last than no update.
          RMDir /r "$INSTDIR\previous"
          Call CheckSpace
        ${ElseIf} ${FileExists} "$INSTDIR\previous\*.*"
        ${AndIf} $INSTDIR == $PreviousDir
        ${AndIf} $R1 == $R3
          ; The same in a folder of the user's own, once it's looked through (below).
          ; Not where the full drive is another one: that makes no room there.
          StrCpy $SpaceShort 1
        ${Else}
          SetErrors
        ${EndIf}
      ${EndIf}
    ${EndIf}
    ${If} ${Errors}
      Call HoldAutoUpdates
      !insertmacro StopSetup "${SPACE_ERROR}" "not enough free space" "no_space"
    ${EndIf}
    ; The default folder is admin-only. Elsewhere: the setup window's check
    ; (/ADMINONLY), or, for an update, what the last install found, but below
    ; Program Files what the folders above allow now.
    StrCpy $AdminOnly 0
    ${If} $INSTDIR == "$PROGRAMFILES64\${APP}"
      StrCpy $AdminOnly 1
    ${Else}
      StrCpy $CustomFolder 1
      ${GetParameters} $R0
      ClearErrors
      ${GetOptions} $R0 "/ADMINONLY=" $R1
      ${If} ${Errors}
        ${If} $INSTDIR == $PreviousDir
          ReadRegDWORD $AdminOnly HKLM "Software\${APP}" "AdminOnlyFolder"
        ${EndIf}
        !insertmacro CheckBelowProgramFiles
      ${ElseIf} $R1 == 1
        StrCpy $AdminOnly 1
      ${EndIf}
      ${If} $INSTDIR == $PreviousDir
        ReadRegDWORD $Renew HKLM "Software\${APP}" "RenewFolder"
        ${If} $AdminOnly == 2
          StrCpy $AdminOnly 1
        ${EndIf}
      ${EndIf}
      ${If} $AdminOnly != 1
        StrCpy $AdminOnly 0
      ${EndIf}
      ${If} $INSTDIR != $PreviousDir
        !insertmacro CheckCustomFolder "" "${INSTALL_FOLDER_ERROR}"
        Call CreateLockedInstallDir
        ${If} ${Errors}
          !insertmacro Progress "error ${INSTALL_FOLDER_ERROR}"
          SetErrorLevel 2
          Quit
        ${EndIf}
      ${EndIf}
      ${If} $SpaceShort == 1
        ; Still before anything is closed. Others could have changed a folder that
        ; doesn't pass: nothing in it is deleted for this.
        !insertmacro RunFolderCheck "-Existing"
        ClearErrors
        ${If} $0 == 0
        ${AndIf} $Renew != 1
          RMDir /r "$INSTDIR\previous"
          Call CheckSpace
        ${Else}
          SetErrors
        ${EndIf}
        ${If} ${Errors}
          !insertmacro StopSetup "${SPACE_ERROR}" "not enough free space" "no_space"
        ${EndIf}
      ${EndIf}
      ; Neither may do what follows for a folder that doesn't pass: that empties it, with the
      ; version in it that stays.
      StrCpy $R8 $UnpackOnly
      ${GetParameters} $R0
      ClearErrors
      ${GetOptions} $R0 "/DISCARD" $R1
      ${IfNot} ${Errors}
        StrCpy $R8 1
      ${EndIf}
      ClearErrors
      ${If} $R8 == 1
        !insertmacro RunFolderCheck "-Existing"
        ${If} $0 != 0
        ${OrIf} $Renew == 1
          SetErrorLevel 4
          Quit
        ${EndIf}
      ${EndIf}
      !insertmacro CheckCustomFolder "-Existing" "${INSTALL_FOLDER_ERROR}"
      StrCpy $DirChecked 1
    ${EndIf}
    ; The same for a setup from before OnlySetup, which looks at this one. Held until the
    ; files are in their place, and then gone.
    ${If} $CustomFolder != 1
      ; Below Program Files, where only administrators can add anything.
      CreateDirectory "$INSTDIR"
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\*.*"
      ; GENERIC_WRITE, shared with nobody, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE.
      System::Call 'kernel32::CreateFileW(w "$INSTDIR\setup.busy", i 0x40000000, i 0, p 0, i 2, i 0x04000000, p 0) p .r1 ?e'
      Pop $0
      StrCpy $SetupLock $1
      ${If} $1 == -1
      ${AndIf} $0 == 32 ; ERROR_SHARING_VIOLATION
        !insertmacro Progress "error ${RUNNING_ERROR}"
        SetErrorLevel 2
        Quit
      ${EndIf}
    ${EndIf}
    ; The trial failed, or nobody was there for it.
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/DISCARD" $R1
    ${IfNot} ${Errors}
      Delete "$INSTDIR\new.version"
      ReadRegDWORD $R0 HKLM "Software\${APP}" "Updating"
      ${If} $R0 == ""
        RMDir /r "$INSTDIR\new"
      ${EndIf}
      SetErrorLevel 0
      Quit
    ${EndIf}
    ${If} $UnpackOnly == 1
      ReadRegDWORD $R0 HKLM "Software\${APP}" "Updating"
      ${If} $R0 != ""
        ; An update that was cut off has to be finished first, without the app.
        SetErrorLevel 4
        Quit
      ${EndIf}
    ${Else}
      !insertmacro Progress "step closing"
      !insertmacro SignalCopies "Update"
      ReadRegDWORD $R0 HKLM "Software\${APP}" "Updating"
      ; Nobody heard it: a copy from before 0.1.8 may run, and is asked once the new
      ; version is there to do it. Finishing an update that was cut off can't wait for that.
      ${If} $HeardAsk == 1
      ${OrIf} $R0 != ""
        !insertmacro WaitForApp
      ${EndIf}
    ${EndIf}
    !insertmacro Progress "step files"
    ; Emptied above, if this folder had to be made new. Nobody else changes it now.
    Call FindUnpacked
    Delete "$INSTDIR\new.version"
    ; What an update that was cut off still had to put in its place goes
    ; first, so this one starts from a whole version, and has it to go back to.
    ReadRegDWORD $R0 HKLM "Software\${APP}" "Updating"
    ${If} $R0 != ""
      !insertmacro RunUpdater '--finish --dir "$INSTDIR"'
      !insertmacro StopUnlessInPlace
      StrCpy $Unpacked 0
      RMDir /r "$INSTDIR\new"
      ClearErrors
      Call CheckSpace
      ${If} ${Errors}
        Call HoldAutoUpdates
        !insertmacro StopSetup "${SPACE_ERROR}" "not enough free space" "no_space"
      ${EndIf}
    ${EndIf}
    ${If} $Unpacked != 1
      RMDir /r "$INSTDIR\new"
    ${EndIf}
    !insertmacro DeleteSetAside ""
    ; From 0.1.8, cut off there.
    Delete "$INSTDIR\finish-update.cmd"
    StrCpy $AppDir "$INSTDIR\new"
  ${EndIf}

  ; One copy of the files, for either use: an install puts them beside the old
  ; ones, which stay as they are until all the new ones are there. A silent
  ; install skips a file it can't write and only sets the error flag.
  ClearErrors
  ${If} $Unpacked != 1
    SetOutPath "$AppDir"
    File /r "${STAGE}\*.*"
  ${EndIf}
  StrCpy $R6 0
  ${If} ${Errors}
    StrCpy $R6 1
  ${EndIf}

  ${If} $Interactive == 1
    Rename "$AppDir\${EXE}" "$AppDir\${SETUP_EXE}"
    StrCpy $R9 ""
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/EVERYONE" $R1
    ${IfNot} ${Errors}
      StrCpy $R9 " --everyone"
    ${EndIf}
    ExecWait '"$AppDir\${SETUP_EXE}" --setup --installer "$EXEPATH"$R9' $0
    ; Out of the temporary folder, so it can be deleted.
    SetOutPath "$TEMP"
    SetErrorLevel $0
    Return
  ${EndIf}

  ; Out of the folder with the new files, so it can be removed.
  SetOutPath "$INSTDIR"
  ${If} $R6 == 1
  ${OrIfNot} ${FileExists} "$INSTDIR\new\${EXE}"
    RMDir /r "$INSTDIR\new"
    !insertmacro StopFailedSetup "${UNPACK_ERROR}" "couldn't unpack the files" "unpack"
  ${EndIf}
  ${If} $UnpackOnly == 1
    ${If} $CustomFolder == 1
      ; The next setup looks through them too, and on some PCs they belong to the account
      ; that answered the administrator prompt.
      nsExec::Exec '"$SYSDIR\icacls.exe" "$INSTDIR\new" /L /setowner *S-1-5-32-544 /T'
      Pop $0
      ${If} $0 != 0
        RMDir /r "$INSTDIR\new"
        !insertmacro StopFailedSetup "${UNPACK_ERROR}" "couldn't take over the unpacked files" "unpack"
      ${EndIf}
    ${EndIf}
    ; On the disk before the note that it's all there.
    Call FlushDrive
    FileOpen $0 "$INSTDIR\new.version" w
    FileWrite $0 "${DISPLAY_VERSION}"
    FileClose $0
    SetErrorLevel 0
    Quit
  ${EndIf}
  ; Before the swap: cut off in there, no setup may come for a while.
  Call ReleaseAutoUpdates
  ; Unpacking takes a while: somebody may have opened the app again meanwhile.
  ${If} $OnlyMe == 1
    !insertmacro QuitOwnCopy "Update"
  ${Else}
    !insertmacro SignalCopies "Update"
    !insertmacro AskOlderCopies
    !insertmacro WaitForApp
  ${EndIf}
  ; Beside the one that's in use, which may be running this setup.
  CreateDirectory "$INSTDIR\updater"
  StrCpy $FirstUpdater 0
  ${IfNot} ${FileExists} "$INSTDIR\updater\nectarlink-updater.exe"
    StrCpy $FirstUpdater 1
  ${EndIf}
  StrCpy $NewUpdater 0
  ${IfNot} ${FileExists} "$INSTDIR\updater\${UPDATER_NAME}"
    StrCpy $NewUpdater 1
  ${EndIf}
  ; Under its own name only once it's whole and on the disk: cut off before that,
  ; the tasks would run half a program. One that's there may not be whole either.
  ; If it can't be replaced it runs, and so it is.
  ; With the time it's written, not the time it was built: of several, the last one counts.
  ClearErrors
  SetDateSave off
  File "/oname=$INSTDIR\updater\${UPDATER_NAME}.part" "${UPDATER}"
  SetDateSave on
  ${If} ${Errors}
    Delete "$INSTDIR\updater\${UPDATER_NAME}.part"
    RMDir "$INSTDIR\updater"
    RMDir /r "$INSTDIR\new"
    !insertmacro StopFailedSetup "${UNPACK_ERROR}" "couldn't unpack the updater" "unpack"
  ${EndIf}
  Call FlushDrive
  ; MOVEFILE_REPLACE_EXISTING and MOVEFILE_WRITE_THROUGH.
  System::Call 'kernel32::MoveFileExW(w "$INSTDIR\updater\${UPDATER_NAME}.part", w "$INSTDIR\updater\${UPDATER_NAME}", i 9)'
  Delete "$INSTDIR\updater\${UPDATER_NAME}.part"
  StrCpy $R9 ""
  ${If} $OnlyMe == 1
    StrCpy $R9 "--only-me "
    Call NoteOnlyMe
  ${Else}
    Call RegisterFinishTask
  ${EndIf}
  ; Puts "new" in place by renaming. Cut off, the task goes on with it.
  ; It stays noted as cut off until --register below.
  !insertmacro RunUpdater '$R9--swap --dir "$INSTDIR" --to ${DISPLAY_VERSION} --oldest-ok ${OLDEST_OK} --admin-only $AdminOnly'
  ${If} $0 != 0
    StrCpy $R7 $0
    ; Still under way: not even the old files could all be put back, or something
    ; ended the updater. It goes on later, and needs what's in "new".
    ReadRegDWORD $R0 HKLM "Software\${APP}" "Updating"
    ${If} $OnlyMe == 1
      ReadRegDWORD $R0 HKCU "${MINE_KEY}" "Updating"
    ${EndIf}
    ${If} $R0 == ""
      RMDir /r "$INSTDIR\new"
      ${If} $NewUpdater == 1
        Delete "$INSTDIR\updater\${UPDATER_NAME}"
      ${EndIf}
      ${If} $OnlyMe == 1
        Call ForgetOnlyMe
      ${ElseIf} $FirstUpdater == 1
        Call DropFirstUpdater
      ${EndIf}
      ; Only when it's empty.
      RMDir "$INSTDIR\updater"
    ${EndIf}
    StrCpy $0 $R7
    !insertmacro StopUnlessInPlace
  ${EndIf}
  ; Everything in the folder gets its owner below, and nobody else can open
  ; this one.
  ${If} $SetupLock > 0
    System::Call 'kernel32::CloseHandle(p $SetupLock)'
  ${EndIf}
  ; Windows' camera service and LogonUI may still have the old webcam and
  ; sign-in DLLs loaded.
  !insertmacro DeleteSetAside ""
  ${If} $OnlyMe != 1
    ; It never has one's own copy of them.
    Call LetCameraServiceGo
  ${EndIf}
  !insertmacro DeleteSetAside "/REBOOTOK"

  ; The one from before goes back with its version.
  ${If} ${FileExists} "$INSTDIR\previous\${EXE}"
    Rename "$INSTDIR\uninstall.exe" "$INSTDIR\previous\uninstall.exe"
  ${EndIf}
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ${If} $OnlyMe == 1
    Call FinishOnlyMe
    Goto finished
  ${EndIf}
  ${If} $CustomFolder == 1
    ; Include newly extracted directories and the uninstaller itself.
    nsExec::Exec '"$SYSDIR\icacls.exe" "$INSTDIR" /L /setowner *S-1-5-32-544 /T'
    Pop $0
    ${If} $0 != 0
      !insertmacro StopSetup "${INSTALL_FOLDER_ERROR}" "couldn't lock the folder" "other"
    ${EndIf}
  ${EndIf}

  ; Phones reach this PC over UDP (QUIC) and find it with mDNS. An older
  ; setup's rule (Nectarlink) stays until uninstall: removing it by name could
  ; remove the prompt's rules too.
  !insertmacro Progress "step firewall"
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="${FIREWALL_RULE}" dir=in'
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="${FIREWALL_RULE}" dir=in action=allow program="$INSTDIR\${EXE}" enable=yes profile=private,domain description="Lets paired phones connect to NectarLink."'

  !insertmacro Progress "step updates"
  ; Shared folder for update downloads and channel choice: any signed-in user
  ; on this PC may update them, and the update task checks the download's
  ; SHA-256 in SystemTemp before running it.
  ; Owned by administrators, and set on the folder alone: never /T, which
  ; would follow a junction a user put inside to wherever it points. Users
  ; may add files and folders and change what's in it, but not delete or
  ; replace the folder itself, nor empty it (KeepUpdatesFolder), so it can't
  ; become a junction to somewhere else later. A link already there is removed first, and /L never follows
  ; one, so these grants can't land on another folder.
  !insertmacro RemoveIfLink "$APPDATA\${APP}"
  !insertmacro RemoveIfLink "$APPDATA\${APP}\updates"
  CreateDirectory "$APPDATA\${APP}\updates"
  nsExec::Exec '"$SYSDIR\icacls.exe" "$APPDATA\${APP}" /L /setowner *S-1-5-32-544'
  nsExec::Exec '"$SYSDIR\icacls.exe" "$APPDATA\${APP}" /L /reset'
  nsExec::Exec '"$SYSDIR\icacls.exe" "$APPDATA\${APP}" /L /inheritance:r /grant *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F *S-1-5-32-545:(RX,WD,AD) *S-1-5-32-545:(OI)(CI)(IO)M'
  ; The downloads folder in it the same way: users change what's in it, but
  ; can't delete it and put a junction in its place. Reset first, so no
  ; permission given on it before setup stays.
  nsExec::Exec '"$SYSDIR\icacls.exe" "$APPDATA\${APP}\updates" /L /setowner *S-1-5-32-544'
  nsExec::Exec '"$SYSDIR\icacls.exe" "$APPDATA\${APP}\updates" /L /reset'
  nsExec::Exec '"$SYSDIR\icacls.exe" "$APPDATA\${APP}\updates" /L /inheritance:r /grant *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F *S-1-5-32-545:(RX,WD,AD) *S-1-5-32-545:(OI)(CI)(IO)M'
  Call KeepUpdatesFolder
  ; The new updater, the place where each account keeps its "off" for updates
  ; that install by themselves (desktop/update/src/win/update_off.rs), and the
  ; task that runs the updater as SYSTEM, where only administrators can change
  ; this folder. Without the task updates ask for permission.
  !insertmacro RunUpdater '--register --dir "$INSTDIR" --admin-only $AdminOnly'
  Call RegisterTasks
  ; Administrator prompts on a phone (off by default): only where a phone was let in.
  ; The task runs updater\nectarlink-updater.exe too, so an update has nothing to change
  ; in it; it's made again in case its definition changed. Not as administrator from a
  ; folder others can change: there the task goes.
  ClearErrors
  EnumRegKey $0 HKLM "Software\${APP}\SecureDesktop\Users" 0
  ${If} $0 != ""
    ${If} $AdminOnly == 1
      nsExec::Exec /TIMEOUT=120000 '"$INSTDIR\${EXE}" --secure-desktop-repair-task'
    ${Else}
      nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${PROMPTS_TASK}" /F'
    ${EndIf}
    Pop $0
  ${EndIf}
  ClearErrors

  !insertmacro Progress "step shortcuts"
  Call AddShortcuts

  ; The Windows Share sheet needs the app's sparse package registered, which
  ; Windows allows for an unsigned one only with Developer Mode on. Why it
  ; didn't register goes to sparse-package.log (#84). The update task runs as
  ; SYSTEM, which Windows doesn't allow to register per-user packages; the
  ; app registers it when reopened after an update. So setup goes on after a
  ; minute: security software can hold PowerShell up without a word (#80).
  Delete "$INSTDIR\sparse-package.log"
  System::Call 'kernel32::SetEnvironmentVariableW(w "NECTARLINK_INSTDIR", w "$INSTDIR")'
  nsExec::Exec /TIMEOUT=60000 '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$env:PSModulePath = \"$$PSHOME\Modules\"; if (-not [Security.Principal.WindowsIdentity]::GetCurrent().IsSystem) { try { Add-AppxPackage -Register \"$$env:NECTARLINK_INSTDIR\AppxManifest.xml\" -ExternalLocation $$env:NECTARLINK_INSTDIR -ErrorAction Stop } catch { $$_ | Out-File -Encoding utf8 -LiteralPath \"$$env:NECTARLINK_INSTDIR\sparse-package.log\" } }"'
  ; Registering adds the package's read access and turns the folder's
  ; inheritance back on, which in a chosen folder can let in what the
  ; folder above allows. Keep what it added, inherit nothing.
  ${If} $CustomFolder == 1
    nsExec::Exec '"$SYSDIR\icacls.exe" "$INSTDIR" /L /inheritance:r'
    Pop $0
    ${If} $0 != 0
      !insertmacro StopSetup "${INSTALL_FOLDER_ERROR}" "couldn't lock the folder" "other"
    ${EndIf}
  ${EndIf}

  WriteRegStr HKLM "Software\${APP}" "InstallDir" "$INSTDIR"
  WriteRegDWORD HKLM "Software\${APP}" "AdminOnlyFolder" $AdminOnly
  ${If} $Renew == 1
    WriteRegDWORD HKLM "Software\${APP}" "RenewFolder" 1
  ${Else}
    DeleteRegValue HKLM "Software\${APP}" "RenewFolder"
  ${EndIf}
  ; Application event log source for the unlock credential provider: points
  ; Event Viewer at nectarlink_credprov.dll's message table so entries show
  ; our text without the "description cannot be found" prefix.
  WriteRegExpandStr HKLM "${EVENT_LOG_KEY}" "EventMessageFile" "$INSTDIR\nectarlink_credprov.dll"
  WriteRegDWORD HKLM "${EVENT_LOG_KEY}" "TypesSupported" 7
  ; Offer NectarLink in the Windows tel: picker without selecting a default.
  WriteRegStr HKLM "Software\Classes\${TEL_PROGID}" "" "${DISPLAY}"
  WriteRegStr HKLM "Software\Classes\${TEL_PROGID}" "URL Protocol" ""
  WriteRegStr HKLM "Software\Classes\${TEL_PROGID}\DefaultIcon" "" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKLM "Software\Classes\${TEL_PROGID}\shell\open\command" "" '"$INSTDIR\${EXE}" --tel "%1"'
  WriteRegStr HKLM "${CAPABILITIES_KEY}" "ApplicationName" "${DISPLAY}"
  WriteRegStr HKLM "${CAPABILITIES_KEY}" "ApplicationDescription" "Open telephone links in the NectarLink dialer."
  WriteRegStr HKLM "${CAPABILITIES_KEY}\UrlAssociations" "tel" "${TEL_PROGID}"
  WriteRegStr HKLM "Software\RegisteredApplications" "${DISPLAY}" "${CAPABILITIES_KEY}"
  ; Cloud Files thumbnail provider for phone storage in File Explorer (#1333).
  ; Registered globally only when the install folder and its parents are admin-only,
  ; since Explorer loads this DLL for every signed-in user.
  ${If} $AdminOnly == 1
    WriteRegStr HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}" "" "NectarLink Phone Storage Thumbnail Provider"
    WriteRegDWORD HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}" "DisableProcessIsolation" 1
    WriteRegStr HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}\InprocServer32" "" "$INSTDIR\nectarlink_thumbprov.dll"
    WriteRegStr HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}\InprocServer32" "ThreadingModel" "Both"
  ${Else}
    DeleteRegKey HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}"
    ; Nor do the lock screen and the camera service load theirs from here. An
    ; older version could turn them on in any folder below Program Files.
    DeleteRegKey HKLM "${CREDENTIAL_PROVIDERS_KEY}\${UNLOCK_CLSID}"
    DeleteRegKey HKLM "SOFTWARE\Classes\CLSID\${UNLOCK_CLSID}"
    DeleteRegKey HKLM "${CAMERA_SOURCES_KEY}\${CAMERA_CLSID}"
    DeleteRegKey HKLM "SOFTWARE\Classes\CLSID\${CAMERA_CLSID}"
    DeleteRegKey HKLM "SOFTWARE\Classes\CLSID\${VIDEO_INPUT_CATEGORY}\Instance\${DIRECTSHOW_CLSID}"
    DeleteRegKey HKLM "SOFTWARE\Classes\CLSID\${DIRECTSHOW_CLSID}"
  ${EndIf}
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "${DISPLAY}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "The NectarLink Authors"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/offhive/nectarlink"
  ; Windows Settings > Apps opens NectarLink's own uninstall window.
  WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\${EXE}" --remove'
  WriteRegStr HKLM "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" $0

finished:
  !insertmacro Progress "done"
  !insertmacro UpdateResult "worked"
  !insertmacro UpdateLog "setup finished"

  ; /RUN (the app's own updater): open the new version when done.
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/RUN" $R1
  ${IfNot} ${Errors}
    Call OpenApp
  ${EndIf}
SectionEnd

; A file Explorer still has loaded goes to the temporary folder: only an administrator can have
; Windows delete it at the next restart.
!macro MoveOutInUse FILE
  Delete "$INSTDIR\${FILE}"
  ${If} ${FileExists} "$INSTDIR\${FILE}"
    GetTempFileName $R2
    Delete "$R2"
    Rename "$INSTDIR\${FILE}" "$R2"
  ${EndIf}
!macroend

; Removes this account's own copy. Its data goes with the uninstall window, never here. /MOVED:
; another copy takes its place.
Function un.OnlyMe
  !insertmacro Progress "step closing"
  nsExec::Exec '"$INSTDIR\updater\nectarlink-updater.exe" --only-me --make-way --dir "$INSTDIR" --for Quit'
  Pop $0
  !insertmacro Progress "step cleanup"
  ${un.GetParameters} $R0
  ClearErrors
  ${un.GetOptions} $R0 "/MOVED" $R1
  StrCpy $R5 1
  ${If} ${Errors}
    StrCpy $R5 0
  ${EndIf}
  ReadRegStr $R6 HKLM "Software\${APP}" "InstallDir"
  ${If} $R6 != ""
  ${AndIf} ${FileExists} "$R6\${EXE}"
    StrCpy $R5 1
    ; It starts with Windows instead, if this one did.
    ReadRegStr $R7 HKCU "${RUN_KEY}" "${APP}"
    StrLen $0 '"$INSTDIR\'
    StrCpy $1 $R7 $0
    ${If} $1 == '"$INSTDIR\'
      WriteRegStr HKCU "${RUN_KEY}" "${APP}" '"$R6\${EXE}" --minimized'
    ${EndIf}
  ${EndIf}
  ${If} $R5 == 0
    ; What the app set up in Windows for this account.
    ExecWait '"$INSTDIR\${EXE}" --remove-user-entries'
  ${EndIf}
  ; Only the package of this very folder: another copy may have registered its own by now.
  System::Call 'kernel32::SetEnvironmentVariableW(w "NECTARLINK_INSTDIR", w "$INSTDIR")'
  nsExec::Exec /TIMEOUT=60000 '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$env:PSModulePath = \"$$PSHOME\Modules\"; Get-AppxPackage -Name \"Nectarlink.Desktop\" | Where-Object { $$_.InstallLocation -eq $$env:NECTARLINK_INSTDIR } | Remove-AppxPackage"'
  Pop $0
  DeleteRegValue HKCU "${RUN_ONCE_KEY}" "${SIGN_IN}"
  Delete "$SMPROGRAMS\${DISPLAY}.lnk"
  Delete "$DESKTOP\${DISPLAY}.lnk"
  ; Downloads and what the app and the updater told each other.
  RMDir /r "$LOCALAPPDATA\${APP}\update"
  SetOutPath "$TEMP"
  !insertmacro MoveOutInUse "nectarlink_shellmenu.dll"
  !insertmacro MoveOutInUse "nectarlink_thumbprov.dll"
  !insertmacro MoveOutInUse "nectarlink-agent.exe"
  !insertmacro MoveOutInUse "updater\nectarlink-updater.exe"
  !insertmacro MoveOutInUse "vcruntime140.dll"
  !insertmacro MoveOutInUse "vcruntime140_1.dll"
  !insertmacro MoveOutInUse "msvcp140.dll"
  RMDir /r "$INSTDIR"
  DeleteRegValue HKCU "Software\RegisteredApplications" "${DISPLAY}"
  DeleteRegKey HKCU "${CAPABILITIES_KEY}"
  DeleteRegKey HKCU "Software\Classes\${TEL_PROGID}"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${MINE_KEY}"
  ${If} $R5 == 0
    DeleteRegKey HKCU "Software\${APP}"
  ${EndIf}
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  !insertmacro Progress "done"
FunctionEnd

Section "Uninstall"
  ${If} $OnlyMe == 1
    Call un.OnlyMe
    Return
  ${EndIf}
  ${If} $CustomFolder == 1
    ${If} $INSTDIR != $PreviousDir
      !insertmacro Progress "error Couldn't uninstall NectarLink. This isn't the registered installation folder."
      SetErrorLevel 2
      Quit
    ${EndIf}
    !insertmacro CheckBelowProgramFiles
    !insertmacro CheckCustomFolder "-Existing" "${UNINSTALL_FOLDER_ERROR}"
  ${EndIf}
  !insertmacro Progress "step closing"
  !insertmacro QuitRunningApp "Quit"
  ; Final removal only, never an upgrade.
  ; Machine: remove camera and Phone unlock registration and the unlock key,
  ; shared shortcuts, update task, firewall rules and package registrations.
  ; User: --uninstall removes the invoking account's shell entries and startup.
  ; The removal window also cleans its own account after alternate-admin UAC.
  ; Leave other profiles, their data and their per-user settings alone.
  ${If} $AdminOnly == 1
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
    ExecWait '"$INSTDIR\${EXE}" --uninstall'
    ; It gives up on its helper after 30 seconds, but that goes on: taking a very full
    ; phone's folder out of File Explorer takes longer. While it runs, the app's files could
    ; only be noted for the next restart, under names a new install has again by then.
    ; About two minutes: the removal window waits five in all, and clears what's left.
    !insertmacro WaitForAppUpTo 480
  ${EndIf}

  !insertmacro Progress "step cleanup"
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "\
    $$env:PSModulePath = \"$$PSHOME\Modules\"; \
    Get-AppxPackage -AllUsers -Name \"Nectarlink.Desktop\" | ForEach-Object { \
      $$package = $$_; foreach ($$user in $$package.PackageUserInformation) { \
        if ($$user.InstallState -eq \"Installed\") { \
          try { Remove-AppxPackage -Package $$package.PackageFullName -User $$user.UserSecurityId.Sid -ErrorAction Stop } \
          catch { Write-Warning (\"Package removal failed for \" + $$user.UserSecurityId.Sid + \": \" + $$_.Exception.Message) } \
        } \
      } \
    }"'
  Pop $0
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="${FIREWALL_RULE}" dir=in'
  ; With the app gone, every other rule for it goes too: an older setup's
  ; (Nectarlink) and the ones Windows made from its prompt.
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name=all dir=in program="$INSTDIR\${EXE}"'
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${UPDATE_TASK}" /F'
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${WATCH_TASK}" /F'
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${PROMPTS_TASK}" /F'
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${FINISH_TASK}" /F'
  ; Users can write here, so only our own files go, and the folders only
  ; when empty: a recursive delete as administrator could follow a junction.
  ; A link in place of either folder is removed rather than followed.
  !insertmacro RemoveIfLink "$APPDATA\${APP}"
  !insertmacro RemoveIfLink "$APPDATA\${APP}\updates"
  ; Nobody else adds anything from here on. The file setup keeps in the
  ; downloads folder goes last: until then it can't become a link.
  ${If} ${FileExists} "$APPDATA\${APP}\*.*"
    !insertmacro OnlyAdministrators "$APPDATA\${APP}"
  ${EndIf}
  ${If} ${FileExists} "$APPDATA\${APP}\updates\*.*"
    !insertmacro OnlyAdministrators "$APPDATA\${APP}\updates"
  ${EndIf}
  Delete "$APPDATA\${APP}\updates\*.exe"
  Delete "$APPDATA\${APP}\updates\*.part"
  Delete "$APPDATA\${APP}\updates\update.sig.json"
  Delete "$APPDATA\${APP}\update-channel"
  Delete "$APPDATA\${APP}\update-auto"
  Delete "$APPDATA\${APP}\update-trial"
  Delete "$APPDATA\${APP}\update-ask"
  Delete "$APPDATA\${APP}\update-feed.json"
  Delete "$APPDATA\${APP}\updates\keep.*"
  RMDir "$APPDATA\${APP}\updates"
  RMDir "$APPDATA\${APP}"
  Delete "$SMPROGRAMS\${DISPLAY}.lnk"
  Delete "$DESKTOP\${DISPLAY}.lnk"
  ; Only ever a folder of our own (a silent install can be pointed
  ; anywhere with /D): never everything in, say, C:\. What the camera
  ; service still has loaded goes at the next restart.
  ${GetFileName} "$INSTDIR" $0
  ${If} $0 == "${APP}"
    !insertmacro MoveAsideCameraFiles
    RMDir /r /REBOOTOK "$INSTDIR"
  ${Else}
    Delete "$INSTDIR\${EXE}"
    !insertmacro MoveAsideInUse "nectarlink-agent.exe"
    !insertmacro MoveAsideInUse "nectarlink_vcam.dll"
    !insertmacro MoveAsideInUse "nectarlink_credprov.dll"
    !insertmacro MoveAsideInUse "nectarlink_shellmenu.dll"
    !insertmacro MoveAsideInUse "nectarlink_thumbprov.dll"
    Delete "$INSTDIR\AppxManifest.xml"
    RMDir /r "$INSTDIR\Assets"
    Delete "$INSTDIR\sparse-package.log"
    Delete "$INSTDIR\update.log"
    Delete "$INSTDIR\update-result.json"
    Delete "$INSTDIR\new.version"
    RMDir /r /REBOOTOK "$INSTDIR\updater"
    RMDir /r /REBOOTOK "$INSTDIR\previous"
    Delete "$INSTDIR\previous.added"
    Delete "$INSTDIR\files.txt"
    Delete "$INSTDIR\uninstall.exe"
  ${EndIf}

  DeleteRegValue HKLM "Software\RegisteredApplications" "${DISPLAY}"
  DeleteRegKey HKLM "Software\Classes\${TEL_PROGID}"
  ; File Explorer thumbnail provider: remove its COM class and any leftover
  ; ThumbnailProvider value on NectarLink sync roots (even for other users).
  DeleteRegKey HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}"
  StrCpy $0 0
  ${Do}
    EnumRegKey $1 HKLM "${SYNC_ROOT_MANAGER_KEY}" $0
    ${If} $1 == ""
      ${Break}
    ${EndIf}
    StrCpy $2 $1 11
    ${If} $2 == "Nectarlink!"
      ReadRegStr $3 HKLM "${SYNC_ROOT_MANAGER_KEY}\$1" "ThumbnailProvider"
      ${If} $3 == "${THUMBPROV_CLSID}"
        DeleteRegValue HKLM "${SYNC_ROOT_MANAGER_KEY}\$1" "ThumbnailProvider"
      ${EndIf}
    ${EndIf}
    IntOp $0 $0 + 1
  ${Loop}
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  DeleteRegKey HKLM "${UNINSTALL_KEY}"
  DeleteRegKey HKLM "Software\${APP}"
  ; Unlock with phone: the lock screen stops offering it with the app gone.
  DeleteRegKey HKLM "${CREDENTIAL_PROVIDERS_KEY}\${UNLOCK_CLSID}"
  DeleteRegKey HKLM "SOFTWARE\Classes\CLSID\${UNLOCK_CLSID}"
  DeleteRegKey HKLM "${EVENT_LOG_KEY}"
  !insertmacro Progress "done"
SectionEnd
