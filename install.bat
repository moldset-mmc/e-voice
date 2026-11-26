@echo off
setlocal
pushd "%~dp0" || exit /b 1
"%~dp0evoice.exe" install
set "evoice_install_exit=%errorlevel%"
popd
if not "%evoice_install_exit%"=="0" pause
exit /b %evoice_install_exit%
