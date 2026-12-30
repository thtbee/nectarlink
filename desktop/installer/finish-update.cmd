@echo off
rem SPDX-License-Identifier: GPL-3.0-or-later
rem Additional permission: LICENSES/APP-STORE-EXCEPTION.md
rem
rem Finishes an update that was cut off (a shutdown, a power cut) while setup
rem put the new files in place of the old ones: what's still in "new" goes to
rem its place, whichever half came first. The app may not start in between, so
rem nothing here needs it. Setup leaves this in the install folder with a task
rem that runs it as SYSTEM at the next start or sign-in and every 5 minutes, for
rem only as long as that takes, and only where nobody but administrators can
rem change the folder.
rem
rem   finish-update.cmd SUFFIX VERSION    old files go to <name>.SUFFIX.old
setlocal DisableDelayedExpansion
set "TASKS=%SystemRoot%\System32\schtasks.exe"
set "REG=%SystemRoot%\System32\reg.exe"
cd /d "%~dp0" || exit /b 1
rem Setup keeps this file open for as long as it runs.
if exist "update.busy" del /f /q "update.busy" >nul 2>&1
if exist "update.busy" exit /b 0
if not exist "new\" goto finished
for %%F in (tls networkinformation Qt6Svg.dll) do (
    if not exist "new\%%F" if exist "%%F" move /y "%%F" "%%F.%~1.old" >nul 2>&1
)
for /f "delims=" %%F in ('dir /b /a "new"') do call :swap "%%F" "%~1"
rd "new" 2>nul
rem Something is held: the task stays, and tries again soon.
if exist "new\" exit /b 1
:finished
"%REG%" add "HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink" /v DisplayVersion /t REG_SZ /d "%~2" /f >nul 2>&1
rem Setup turned automatic updates off for the old version after it failed a few
rem times (HoldAutoUpdates in nectarlink.nsi). This one is in place. Its "off" has a
rem line end, so 5 bytes: one somebody chose has 3, and stays.
"%REG%" query "HKLM\Software\Nectarlink" /v AutoUpdatesHeld >nul 2>&1 && for %%F in ("%ProgramData%\Nectarlink\update-auto") do if "%%~zF"=="5" del /f /q "%%~F" >nul 2>&1
"%REG%" delete "HKLM\Software\Nectarlink" /v AutoUpdatesHeld /f >nul 2>&1
"%REG%" delete "HKLM\Software\Nectarlink" /v FailedUpdates /f >nul 2>&1
del /f /q "*.%~1.old" >nul 2>&1
for /d %%D in ("*.%~1.old") do rd /s /q "%%D" 2>nul
"%REG%" delete "HKLM\Software\Nectarlink" /v Updating /f >nul 2>&1
"%TASKS%" /Delete /TN "Nectarlink Finish Update" /F >nul 2>&1
rem Its own file goes last: nothing after this line is read.
(del /f /q "%~f0" >nul 2>&1 & exit /b 0)

:swap
if exist "%~1" move /y "%~1" "%~1.%~2.old" >nul 2>&1 || exit /b 1
move /y "new\%~1" "%~1" >nul 2>&1 && exit /b 0
if exist "%~1.%~2.old" move /y "%~1.%~2.old" "%~1" >nul 2>&1
exit /b 1
