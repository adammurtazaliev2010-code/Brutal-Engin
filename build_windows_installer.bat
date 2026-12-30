@echo off
chcp 65001 >nul
cd /d "%~dp0"
rem Makes installer_out\BrutalEngineSetup.exe on a Windows PC that has Rust and Inno Setup 6.
rem (The easy way without installing anything is the GitHub workflow, see docs/INSTALLER.md.)
cargo build --release -p brutal_editor || exit /b 1
if exist dist_win rmdir /s /q dist_win
mkdir dist_win
copy target\release\editor.exe dist_win\ >nul
copy target\release\player.exe dist_win\ >nul
copy README.md dist_win\ >nul
xcopy docs dist_win\docs\ /e /i /q >nul
set ISCC="%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not exist %ISCC% set ISCC="%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
%ISCC% installer\brutal.iss || exit /b 1
echo Готово: installer_out\BrutalEngineSetup.exe
