REM Copyright (c) 2026 Edoardo Guerra
REM SPDX-License-Identifier: GPL-3.0-or-later
REM Additional terms (GPLv3 section 7): see the file NOTICE.

@echo off
rem Runs setup-windows.ps1 without being blocked by PowerShell's execution policy
rem (the policy is bypassed for this one process only). Arguments are passed on:
rem     scripts\setup-windows.cmd -Check
rem     scripts\setup-windows.cmd -SkipBuild
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup-windows.ps1" %*
set EXITCODE=%ERRORLEVEL%
rem When started by double-click, keep the window open so the result can be read.
echo %cmdcmdline% | find /i "%~nx0" >nul
if not errorlevel 1 pause
exit /b %EXITCODE%
