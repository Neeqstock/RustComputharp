@echo off
setlocal
pushd "%~dp0"
if errorlevel 1 exit /b 1
"%~dp0computharp.exe" %*
set "result=%ERRORLEVEL%"
popd
if not "%result%"=="0" (
    echo Computharp exited with error %result%. 1>&2
    pause
)
exit /b %result%
