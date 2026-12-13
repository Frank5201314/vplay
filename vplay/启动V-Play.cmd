@echo off
setlocal
if not "%~1"=="" goto engine
if not exist "%~dp0V-Play.exe" (
  echo Missing V-Play.exe. Extract the complete V-Play ZIP before starting.
  pause
  exit /b 1
)
start "" "%~dp0V-Play.exe"
exit /b %errorlevel%

:engine
"%~dp0junqi-play.exe" %*
exit /b %errorlevel%
