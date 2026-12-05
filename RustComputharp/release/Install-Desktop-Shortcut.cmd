@echo off
setlocal
set "COMPUTHARP_PACKAGE_DIR=%~dp0"
powershell.exe -NoLogo -NoProfile -Command "$ErrorActionPreference = 'Stop'; $dir = $env:COMPUTHARP_PACKAGE_DIR; foreach ($file in @('computharp.exe', 'Launch-Computharp.cmd', 'ComputharpIcon.ico')) { if (!(Test-Path -LiteralPath (Join-Path $dir $file) -PathType Leaf)) { throw ('Missing package file: ' + $file) } }; $shell = New-Object -ComObject WScript.Shell; $shortcut = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Desktop')) 'Computharp.lnk')); $shortcut.TargetPath = Join-Path $dir 'Launch-Computharp.cmd'; $shortcut.WorkingDirectory = $dir; $shortcut.IconLocation = Join-Path $dir 'ComputharpIcon.ico'; $shortcut.Save()"
if errorlevel 1 (
    echo Could not install the Computharp desktop shortcut. 1>&2
    pause
    exit /b 1
)
echo Computharp desktop shortcut installed.
