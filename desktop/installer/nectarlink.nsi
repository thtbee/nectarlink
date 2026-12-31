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
; The setup window can pick another folder (#102): /D=<folder> (last, as
; NSIS wants) and /ADMINONLY=1 when only administrators can change the
; folders above it. Updates go to the folder of the last install. The app's
; update task runs it as SYSTEM, and installing runs the old copy to close
; it, so that only happens where nobody else can swap the files: the default
; folder, or one above which only administrators can change anything.
; Elsewhere updates ask for permission instead. Every other folder, also one
; below Program Files, is locked like Program Files.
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
; and its Qt files), UNPACKED_MB (how much that is), ICON, OUTFILE.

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
; 1 when a running copy was asked to quit (SignalCopies).
Var HeardAsk
; update.busy, open while files are swapped (finish-update.cmd).
Var Busy
; setup.busy, open so no second setup starts (0: not taken).
Var SetupLock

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
!define UNPACK_ERROR "Setup couldn't unpack NectarLink's files. Check the drive and try again."
; What setup needs beside the files themselves, in MB: the last bits of a
; drive are never all to be had.
!define SPARE_MB 50
; With $R2 to $R4 as CheckSpace leaves them.
!define SPACE_ERROR "NectarLink needs $R2 MB of free space on drive $R3, which has $R4 MB. Free up some space and try again."
!define FINISH_TASK "Nectarlink Finish Update"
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
    ; Without /D (an update): where the last install went. InstallDirRegKey
    ; can't say, as it reads the 32-bit registry before SetRegView.
    ${If} $INSTDIR == "$PROGRAMFILES64\${APP}"
      ReadRegStr $0 HKLM "Software\${APP}" "InstallDir"
      ; An update that was cut off can have left the folder without the app.
      ReadRegDWORD $1 HKLM "Software\${APP}" "Updating"
      ${If} $0 != ""
        ${If} $1 == 1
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
      MessageBox MB_ICONSTOP "${SPACE_ERROR}"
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

; Has the running copies quit, for KIND (Update or Quit), and waits for them,
; so the files can be replaced or removed. The setup and uninstall windows run
; under other names, so they're left alone.
!macro QuitRunningApp KIND
  !insertmacro SignalCopies "${KIND}"
  !insertmacro WaitForApp
!macroend

; Waits for every copy of the app to close, by image name, and ends any
; still open after 5 seconds, or 45 when one was asked: it may first save a
; recording, for up to 30, and quitting takes up to 10.
!macro WaitForApp
  StrCpy $R0 0
  StrCpy $R2 25
  ${If} $HeardAsk == 1
    StrCpy $R2 225
  ${EndIf}
  ${Do}
    nsExec::Exec '"$SYSDIR\cmd.exe" /d /s /c ""$SYSDIR\tasklist.exe" /FI "IMAGENAME eq ${EXE}" /NH | "$SYSDIR\find.exe" /I "${EXE}""'
    Pop $R1
    ${If} $R1 != 0
      ${Break}
    ${EndIf}
    ${If} $R0 >= $R2
      ; Copies from before 0.1.8, or one that's stuck.
      nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM ${EXE}'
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

; Renames $R1 to $R2, waiting up to 20 s in all ($R9 counts the tries) for
; whatever has it open, such as a virus scanner. Sets the error flag when it
; can't. A DLL a program has loaded can be renamed, but not a file that's held
; open, nor a folder with one in it.
Function RenameWaiting
  ${Do}
    ClearErrors
    Rename "$R1" "$R2"
    ${IfNot} ${Errors}
      Return
    ${EndIf}
    IntOp $R9 $R9 + 1
    ${If} $R9 >= 40
      SetErrors
      Return
    ${EndIf}
    Sleep 500
  ${Loop}
FunctionEnd

; Puts $R4 from $INSTDIR\new in its place, and what was there under
; "$R4.$R7.old". The name goes on the stack, for SwapBack. $R6: 1 when it
; can't.
Function SwapOne
  Push $R4
  IntOp $R8 $R8 + 1
  ${If} ${FileExists} "$INSTDIR\$R4"
    StrCpy $R1 "$INSTDIR\$R4"
    StrCpy $R2 "$INSTDIR\$R4.$R7.old"
    Call RenameWaiting
    ${If} ${Errors}
      StrCpy $R6 1
      Return
    ${EndIf}
  ${EndIf}
  StrCpy $R1 "$INSTDIR\new\$R4"
  StrCpy $R2 "$INSTDIR\$R4"
  Call RenameWaiting
  ${If} ${Errors}
    StrCpy $R6 1
  ${EndIf}
FunctionEnd

; Something this version no longer ships goes too: Qt loads every plugin it
; finds.
!macro SwapOut NAME
  ${If} $R6 == 0
  ${AndIf} ${FileExists} "$INSTDIR\${NAME}"
  ${AndIfNot} ${FileExists} "$INSTDIR\new\${NAME}"
    StrCpy $R1 "$INSTDIR\${NAME}"
    StrCpy $R2 "$INSTDIR\${NAME}.$R7.old"
    Call RenameWaiting
    ${If} ${Errors}
      StrCpy $R6 1
    ${Else}
      Push "${NAME}"
      IntOp $R8 $R8 + 1
    ${EndIf}
  ${EndIf}
!macroend

; A suffix ($R7) no file set aside has yet.
Function FindSuffix
  StrCpy $R7 1
  ${DoWhile} ${FileExists} "$INSTDIR\*.$R7.old"
    IntOp $R7 $R7 + 1
  ${Loop}
FunctionEnd

; Puts everything in $INSTDIR\new in its place, by renaming: no file is ever
; half written, and until the last one nothing is deleted. The app goes last:
; it knows its version, so while the old one is there the update is offered
; again. $R6: 0 when all of it went, else SwapBack undoes it.
Function SwapIn
  StrCpy $R6 0
  StrCpy $R8 0
  StrCpy $R9 0
  !insertmacro SwapOut "tls"
  !insertmacro SwapOut "networkinformation"
  !insertmacro SwapOut "Qt6Svg.dll"
  ${DoWhile} $R6 == 0
    StrCpy $R4 ""
    ; From the start each time: the folder changes on the way.
    FindFirst $R3 $R5 "$INSTDIR\new\*.*"
    ${DoWhile} $R5 != ""
      ${If} $R5 != "."
      ${AndIf} $R5 != ".."
      ${AndIf} $R5 != "${EXE}"
        StrCpy $R4 $R5
        ${Break}
      ${EndIf}
      FindNext $R3 $R5
    ${Loop}
    FindClose $R3
    ${If} $R4 == ""
      ${IfNot} ${FileExists} "$INSTDIR\new\${EXE}"
        ${Break}
      ${EndIf}
      StrCpy $R4 "${EXE}"
    ${EndIf}
    Call SwapOne
  ${Loop}
FunctionEnd

; Undoes SwapIn. $R6: 0 when every old file is back in its place.
Function SwapBack
  StrCpy $R6 0
  StrCpy $R9 0
  ${DoWhile} $R8 > 0
    Pop $R4
    IntOp $R8 $R8 - 1
    ; In its place already? Then "new" doesn't have it any more.
    ${If} ${FileExists} "$INSTDIR\$R4"
    ${AndIfNot} ${FileExists} "$INSTDIR\new\$R4"
      StrCpy $R1 "$INSTDIR\$R4"
      StrCpy $R2 "$INSTDIR\new\$R4"
      Call RenameWaiting
      ${If} ${Errors}
        StrCpy $R6 1
      ${EndIf}
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\$R4.$R7.old"
      StrCpy $R1 "$INSTDIR\$R4.$R7.old"
      StrCpy $R2 "$INSTDIR\$R4"
      Call RenameWaiting
      ${If} ${Errors}
        StrCpy $R6 1
      ${EndIf}
    ${EndIf}
  ${Loop}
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

; Should setup be ended while it swaps files (a shutdown, a power cut), the
; app may not start any more, so it can't ask for the update again, and the
; update task runs the app. finish-update.cmd needs neither: a task runs it
; as SYSTEM at the next start or sign-in (starting a PC that was shut down
; with fast startup isn't a start), and every 5 minutes until it's done, for
; when only setup was ended or a file was held. Only where nobody else can
; change the folder; elsewhere running setup again finishes it.
Function KeepWayBack
  WriteRegDWORD HKLM "Software\${APP}" "Updating" 1
  FileOpen $Busy "$INSTDIR\update.busy" w
  ${If} $AdminOnly != 1
    Return
  ${EndIf}
  File "/oname=$INSTDIR\finish-update.cmd" "finish-update.cmd"
  InitPluginsDir
  ${WordReplace} "$INSTDIR" "&" "&amp;" "+" $1
  FileOpen $0 "$PLUGINSDIR\finish-task.xml" w
  FileWriteUTF16LE /BOM $0 '<?xml version="1.0" encoding="UTF-16"?>$\r$\n'
  FileWriteUTF16LE $0 '<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">$\r$\n'
  FileWriteUTF16LE $0 '  <RegistrationInfo>$\r$\n'
  FileWriteUTF16LE $0 '    <Description>Finishes an update of NectarLink that was cut off.</Description>$\r$\n'
  FileWriteUTF16LE $0 '    <SecurityDescriptor>D:(A;;FA;;;SY)(A;;FA;;;BA)</SecurityDescriptor>$\r$\n'
  FileWriteUTF16LE $0 '  </RegistrationInfo>$\r$\n'
  FileWriteUTF16LE $0 '  <Triggers><BootTrigger/><LogonTrigger/>$\r$\n'
  FileWriteUTF16LE $0 '    <RegistrationTrigger><Repetition><Interval>PT5M</Interval></Repetition><Delay>PT5M</Delay></RegistrationTrigger>$\r$\n'
  FileWriteUTF16LE $0 '  </Triggers>$\r$\n'
  FileWriteUTF16LE $0 '  <Principals>$\r$\n'
  FileWriteUTF16LE $0 '    <Principal id="Author"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal>$\r$\n'
  FileWriteUTF16LE $0 '  </Principals>$\r$\n'
  FileWriteUTF16LE $0 '  <Settings>$\r$\n'
  FileWriteUTF16LE $0 '    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>$\r$\n'
  FileWriteUTF16LE $0 '    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>$\r$\n'
  FileWriteUTF16LE $0 '    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>$\r$\n'
  FileWriteUTF16LE $0 '    <Enabled>true</Enabled>$\r$\n'
  FileWriteUTF16LE $0 '    <ExecutionTimeLimit>PT5M</ExecutionTimeLimit>$\r$\n'
  FileWriteUTF16LE $0 '  </Settings>$\r$\n'
  FileWriteUTF16LE $0 '  <Actions Context="Author">$\r$\n'
  FileWriteUTF16LE $0 '    <Exec><Command>"$SYSDIR\cmd.exe"</Command><Arguments>/d /s /c ""$1\finish-update.cmd" $R7 ${DISPLAY_VERSION}"</Arguments></Exec>$\r$\n'
  FileWriteUTF16LE $0 '  </Actions>$\r$\n'
  FileWriteUTF16LE $0 '</Task>$\r$\n'
  FileClose $0
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Create /TN "${FINISH_TASK}" /XML "$PLUGINSDIR\finish-task.xml" /F'
  Pop $0
FunctionEnd

; Has Windows write the registry to the disk now: after a power cut the note
; and the task that KeepWayBack made could be missing, with files swapped.
Function FlushRegistry
  ; KEY_READ | KEY_WOW64_64KEY.
  System::Call 'advapi32::RegOpenKeyExW(p 0x80000002, w "Software\${APP}", i 0, i 0x20119, *p .r1) i .r0'
  ${If} $0 == 0
    System::Call 'advapi32::RegFlushKey(p r1)'
    System::Call 'advapi32::RegCloseKey(p r1)'
  ${EndIf}
FunctionEnd

; Every file is in its place, old or new.
Function DropWayBack
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "${FINISH_TASK}" /F'
  Pop $0
  Delete "$INSTDIR\finish-update.cmd"
  DeleteRegValue HKLM "Software\${APP}" "Updating"
  FileClose $Busy
  Delete "$INSTDIR\update.busy"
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

; Setup stops here, with a whole version in place: says why, and opens that
; when it was asked to open the new one.
!define FAILED_CHECK "the folder didn't pass its check"
!macro StopSetup REASON LOG
  !insertmacro Progress "error ${REASON}"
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
!macro StopFailedSetup REASON LOG
  Call CountFailedUpdate
  !insertmacro StopSetup "${REASON}" "${LOG}"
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

; 0.1.8-nightly.10 did updates with a program of its own, and this version
; doesn't. Run by it, by hand or by winget, setup takes away what's left of
; it. Above all what watched a new version, and would put an older one back.
; The program itself goes at the next restart when it's what runs this setup.
Function DropOldUpdater
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "Nectarlink Watch Update" /F'
  Pop $0
  RMDir /r /REBOOTOK "$INSTDIR\updater"
  RMDir /r /REBOOTOK "$INSTDIR\previous"
  RMDir /r /REBOOTOK "$INSTDIR\undone"
  Delete "$INSTDIR\previous.added"
  Delete "$INSTDIR\files.txt"
  Delete "$INSTDIR\new.version"
  Delete "$INSTDIR\update-result.json"
  Delete "$APPDATA\${APP}\update-trial"
  Delete "$APPDATA\${APP}\update-ask"
  DeleteRegValue HKLM "Software\${APP}" "Updating"
  DeleteRegValue HKLM "Software\${APP}" "UpdatingTo"
  DeleteRegValue HKLM "Software\${APP}" "UpdatingAdminOnly"
  DeleteRegValue HKLM "Software\${APP}" "Updater"
  DeleteRegValue HKLM "Software\${APP}" "UpdaterLevel"
  DeleteRegValue HKLM "Software\${APP}" "Previous"
  DeleteRegValue HKLM "Software\${APP}" "PreviousUntil"
  DeleteRegValue HKLM "Software\${APP}" "RanWell"
  DeleteRegValue HKLM "Software\${APP}" "PutInPlace"
  DeleteRegValue HKLM "Software\${APP}" "BadVersion"
  DeleteRegValue HKLM "Software\${APP}" "OldestOk"
  ClearErrors
FunctionEnd

Function OpenApp
  ; Through Explorer, so the app runs as the user and not elevated.
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\${EXE}"'
FunctionEnd

; Validate the whole existing tree before running the app or changing files.
; Don't reset a populated folder to the parent's inherited permissions.
; check-folder.ps1 into $0: 0 when the folder passes, 3 when only entries
; it inherits from the folder above stop it (an older setup left it open).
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
    !insertmacro RunFolderCheck "-Parents"
    ${If} $0 != 0
      StrCpy $AdminOnly 0
    ${EndIf}
  ${EndIf}
!macroend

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
        ; The updater of 0.1.8-nightly.10 waits for this setup: it can't be
        ; deleted, but moved out of its folder.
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
    !insertmacro StopFailedSetup "${reason}" "${FAILED_CHECK}"
    !endif
  ${EndIf}
!macroend

Section "Install"
  ${If} $Interactive == 1
    InitPluginsDir
    StrCpy $AppDir "$PLUGINSDIR\app"
  ${Else}
    ; Updates come when nobody uses the PC, which is also when it goes to sleep:
    ; not before setup ends. ES_CONTINUOUS | ES_SYSTEM_REQUIRED.
    System::Call 'kernel32::SetThreadExecutionState(i 0x80000001)'
    ReadRegStr $PreviousDir HKLM "Software\${APP}" "InstallDir"
    ReadRegDWORD $R0 HKLM "Software\${APP}" "Updating"
    ${If} $PreviousDir != ""
    ${AndIf} $R0 != 1
    ${AndIfNot} ${FileExists} "$PreviousDir\${EXE}"
      StrCpy $PreviousDir ""
    ${EndIf}
    ${If} $INSTDIR == "$PROGRAMFILES64\${APP}"
      StrCpy $DirChecked 1
    ${EndIf}
    ; Before anything is closed, changed or deleted.
    Call CheckSpace
    ${If} ${Errors}
      Call HoldAutoUpdates
      !insertmacro StopSetup "${SPACE_ERROR}" "not enough free space"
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
      !insertmacro CheckCustomFolder "-Existing" "${INSTALL_FOLDER_ERROR}"
      StrCpy $DirChecked 1
    ${EndIf}
    ; One setup at a time: a second one would empty "new" while the first fills
    ; it. Held until the files are in their place, and then gone. Said to its own window only: the
    ; first one still writes update.log and opens the app.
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
    !insertmacro Progress "step closing"
    !insertmacro QuitRunningApp "Update"
    !insertmacro Progress "step files"
    ; What an update that was cut off still had to put in its place goes
    ; first, so this one starts from a whole version, and has it to go back to.
    ReadRegDWORD $R0 HKLM "Software\${APP}" "Updating"
    ${If} $R0 == 1
      ; Held, so the task that finishes it leaves this to setup.
      FileOpen $Busy "$INSTDIR\update.busy" w
      ${If} ${FileExists} "$INSTDIR\new\*.*"
        Call FindSuffix
        Call SwapIn
        ${If} $R6 != 0
          Call SwapBack
          !insertmacro StopFailedSetup "${FILES_ERROR}" "some files were in use"
        ${EndIf}
        ${DoWhile} $R8 > 0
          Pop $0
          IntOp $R8 $R8 - 1
        ${Loop}
      ${EndIf}
      ; That one is whole. Its task may not go on while "new" is filled again:
      ; it would put files in place that are only half there.
      Call DropWayBack
    ${EndIf}
    RMDir /r "$INSTDIR\new"
    !insertmacro DeleteSetAside ""
    StrCpy $AppDir "$INSTDIR\new"
  ${EndIf}

  ; One copy of the files, for either use: an install puts them beside the old
  ; ones, which stay as they are until all the new ones are there. A silent
  ; install skips a file it can't write and only sets the error flag.
  ClearErrors
  SetOutPath "$AppDir"
  File /r "${STAGE}\*.*"
  StrCpy $R6 0
  ${If} ${Errors}
    StrCpy $R6 1
  ${EndIf}

  ${If} $Interactive == 1
    Rename "$AppDir\${EXE}" "$AppDir\${SETUP_EXE}"
    ExecWait '"$AppDir\${SETUP_EXE}" --setup --installer "$EXEPATH"' $0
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
    !insertmacro StopFailedSetup "${UNPACK_ERROR}" "couldn't unpack the files"
  ${EndIf}
  ; Before the swap: cut off in there, no setup may come for a while.
  Call ReleaseAutoUpdates
  ; Unpacking takes a while: somebody may have opened the app again meanwhile.
  !insertmacro QuitRunningApp "Update"
  Call FlushDrive
  Call FindSuffix
  Call KeepWayBack
  Call FlushRegistry
  Call SwapIn
  ; The app goes last. If something else did, a virus scanner or whoever took the
  ; new app away meanwhile: the old one can't stay with the new files.
  ${If} $R6 == 0
    Pop $0
    Push $0
    ${If} $0 != "${EXE}"
      StrCpy $R6 1
    ${EndIf}
  ${EndIf}
  ${If} $R6 != 0
    Call SwapBack
    ${If} $R6 == 0
      Call DropWayBack
      RMDir /r "$INSTDIR\new"
    ${EndIf}
    ; Where even that failed, finish-update.cmd goes on with it.
    !insertmacro StopFailedSetup "${FILES_ERROR}" "some files were in use"
  ${EndIf}
  ${DoWhile} $R8 > 0
    Pop $0
    IntOp $R8 $R8 - 1
  ${Loop}
  Call FlushDrive
  ; What's installed from here on, also when the steps below don't get to run.
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${DISPLAY_VERSION}"
  DeleteRegValue HKLM "Software\${APP}" "FailedUpdates"
  RMDir "$INSTDIR\new"
  Call DropWayBack
  ; Everything in the folder gets its owner below, and nobody else can open
  ; this one.
  ${If} $SetupLock > 0
    System::Call 'kernel32::CloseHandle(p $SetupLock)'
  ${EndIf}
  ; Windows' camera service and LogonUI may still have the old webcam and
  ; sign-in DLLs loaded.
  !insertmacro DeleteSetAside ""
  Call LetCameraServiceGo
  !insertmacro DeleteSetAside "/REBOOTOK"

  WriteUninstaller "$INSTDIR\uninstall.exe"
  ${If} $CustomFolder == 1
    ; Include newly extracted directories and the uninstaller itself.
    nsExec::Exec '"$SYSDIR\icacls.exe" "$INSTDIR" /L /setowner *S-1-5-32-544 /T'
    Pop $0
    ${If} $0 != 0
      !insertmacro StopSetup "${INSTALL_FOLDER_ERROR}" "couldn't lock the folder"
    ${EndIf}
  ${EndIf}

  ; Phones reach this PC over UDP (QUIC) and find it with mDNS. An older
  ; setup's rule (Nectarlink) stays until uninstall: removing it by name could
  ; remove the prompt's rules too.
  !insertmacro Progress "step firewall"
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="${FIREWALL_RULE}" dir=in'
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="${FIREWALL_RULE}" dir=in action=allow program="$INSTDIR\${EXE}" enable=yes profile=private,domain description="Lets paired phones connect to NectarLink."'

  ; Updates without an administrator prompt: a task that runs this app as
  ; SYSTEM to install a newer release (desktop/app/src/updater.rs). Only
  ; SYSTEM and administrators may change it; signed-in users may read and
  ; start it. Registered with schtasks from a task definition rather than
  ; PowerShell, which security software can hold up without a word, leaving
  ; setup stuck at this step.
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
  ${If} $AdminOnly != 1
    ; Updates ask for permission in this folder (see the top of this file).
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "Nectarlink Update" /F'
    Goto updates_done
  ${EndIf}
  InitPluginsDir
  ${WordReplace} "$INSTDIR" "&" "&amp;" "+" $1
  FileOpen $0 "$PLUGINSDIR\update-task.xml" w
  FileWriteUTF16LE /BOM $0 '<?xml version="1.0" encoding="UTF-16"?>$\r$\n'
  FileWriteUTF16LE $0 '<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">$\r$\n'
  FileWriteUTF16LE $0 '  <RegistrationInfo>$\r$\n'
  FileWriteUTF16LE $0 '    <Description>Installs new versions of NectarLink from its GitHub releases.</Description>$\r$\n'
  FileWriteUTF16LE $0 '    <SecurityDescriptor>D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;AU)</SecurityDescriptor>$\r$\n'
  FileWriteUTF16LE $0 '  </RegistrationInfo>$\r$\n'
  FileWriteUTF16LE $0 '  <Principals>$\r$\n'
  FileWriteUTF16LE $0 '    <Principal id="Author"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal>$\r$\n'
  FileWriteUTF16LE $0 '  </Principals>$\r$\n'
  FileWriteUTF16LE $0 '  <Settings>$\r$\n'
  FileWriteUTF16LE $0 '    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>$\r$\n'
  FileWriteUTF16LE $0 '    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>$\r$\n'
  FileWriteUTF16LE $0 '    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>$\r$\n'
  FileWriteUTF16LE $0 '    <AllowStartOnDemand>true</AllowStartOnDemand>$\r$\n'
  FileWriteUTF16LE $0 '    <Enabled>true</Enabled>$\r$\n'
  FileWriteUTF16LE $0 '    <ExecutionTimeLimit>PT30M</ExecutionTimeLimit>$\r$\n'
  FileWriteUTF16LE $0 '  </Settings>$\r$\n'
  FileWriteUTF16LE $0 '  <Actions Context="Author">$\r$\n'
  FileWriteUTF16LE $0 '    <Exec><Command>"$1\${EXE}"</Command><Arguments>--update-service</Arguments></Exec>$\r$\n'
  FileWriteUTF16LE $0 '  </Actions>$\r$\n'
  FileWriteUTF16LE $0 '</Task>$\r$\n'
  FileClose $0
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Create /TN "Nectarlink Update" /XML "$PLUGINSDIR\update-task.xml" /F'
  ; Where each account keeps its "off" for updates that install by
  ; themselves: HKLM\Software\${APP}\UpdateOff, to which every account may
  ; add a key of its own that only it and administrators can delete
  ; (desktop/app/src/win/update_off.rs). Run from this folder, which only
  ; administrators can change. Without it the task installs nothing and
  ; updates ask for an administrator. Not waited for without end: security
  ; software may hold a new program up.
  nsExec::Exec /TIMEOUT=120000 '"$INSTDIR\${EXE}" --set-up-update-choices'
  updates_done:
  Call DropOldUpdater

  !insertmacro Progress "step shortcuts"
  CreateShortCut "$SMPROGRAMS\${DISPLAY}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0 "" "" "Your phone, on your PC"
  ; The desktop shortcut is a choice in the setup window (/DESKTOP=1 or 0).
  ; Without one (the app's updater), a first install adds it and an update
  ; keeps it only if it's still there, so a deleted one stays deleted (#102).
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
      !insertmacro StopSetup "${INSTALL_FOLDER_ERROR}" "couldn't lock the folder"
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
  WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/thtbee/nectarlink"
  ; Windows Settings > Apps opens NectarLink's own uninstall window.
  WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\${EXE}" --remove'
  WriteRegStr HKLM "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" $0

  !insertmacro Progress "done"
  !insertmacro UpdateLog "setup finished"

  ; /RUN (the app's own updater): open the new version when done.
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/RUN" $R1
  ${IfNot} ${Errors}
    Call OpenApp
  ${EndIf}
SectionEnd

Section "Uninstall"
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
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "Nectarlink Update" /F'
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
    ; The updater of 0.1.8-nightly.10 writes it once more after this setup.
    Delete "$INSTDIR\update-result.json"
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
