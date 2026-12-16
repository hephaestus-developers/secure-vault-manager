@echo off
REM ==============================================================================
REM @file packaging/windows/package_windows.bat
REM @brief Wrapper for package_windows.ps1 (Inno Setup EXE, WiX MSI, Portable ZIP)
REM @author Hai Pham Ngoc <ngochai285nd@gmail.com>
REM @copyright (c) 2026 Hephaestus Developers. All rights reserved.
REM
REM Usage: package_windows.bat [--all^|--inno^|--msi^|--portable] [--release^|--debug]
REM ==============================================================================
setlocal

set "SCRIPT_DIR=%~dp0"
set "CONFIG=Release"
set "TARGET=All"

:parse_args
if "%~1"=="" goto run
if /I "%~1"=="/ALL" set "TARGET=All" & shift & goto parse_args
if /I "%~1"=="--all" set "TARGET=All" & shift & goto parse_args
if /I "%~1"=="/INNO" set "TARGET=Inno" & shift & goto parse_args
if /I "%~1"=="--inno" set "TARGET=Inno" & shift & goto parse_args
if /I "%~1"=="/MSI" set "TARGET=Msi" & shift & goto parse_args
if /I "%~1"=="--msi" set "TARGET=Msi" & shift & goto parse_args
if /I "%~1"=="/PORTABLE" set "TARGET=Portable" & shift & goto parse_args
if /I "%~1"=="--portable" set "TARGET=Portable" & shift & goto parse_args
if /I "%~1"=="/RELEASE" set "CONFIG=Release" & shift & goto parse_args
if /I "%~1"=="-r" set "CONFIG=Release" & shift & goto parse_args
if /I "%~1"=="--release" set "CONFIG=Release" & shift & goto parse_args
if /I "%~1"=="/DEBUG" set "CONFIG=Debug" & shift & goto parse_args
if /I "%~1"=="-d" set "CONFIG=Debug" & shift & goto parse_args
if /I "%~1"=="--debug" set "CONFIG=Debug" & shift & goto parse_args
echo Unknown option: %~1
exit /b 1

:run
powershell -NoProfile -ExecutionPolicy Bypass -File "%SCRIPT_DIR%package_windows.ps1" -Configuration %CONFIG% -Target %TARGET%
set "RC=%ERRORLEVEL%"
endlocal & exit /b %RC%
