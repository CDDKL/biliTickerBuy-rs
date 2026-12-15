@echo off
setlocal
cd /d "%~dp0"
btb-server.exe %*
endlocal
