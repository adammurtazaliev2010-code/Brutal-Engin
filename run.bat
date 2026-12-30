@echo off
chcp 65001 >nul
cd /d "%~dp0"
rem Brutal Engine launcher for Windows. Double-click it to open the editor,
rem or: run.bat examples   /   run.bat sprites_2d

where cargo >nul 2>nul
if errorlevel 1 (
  if exist "%USERPROFILE%\.cargo\bin\cargo.exe" (
    set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
  )
)
where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust не найден, скачиваю установщик...
  powershell -NoProfile -Command "Invoke-WebRequest https://win.rustup.rs/x86_64 -OutFile '%TEMP%\rustup-init.exe'"
  "%TEMP%\rustup-init.exe" -y
  set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
  echo.
  echo Если дальше появится ошибка про linker/link.exe, установите "Build Tools for Visual Studio"
  echo с компонентом "Разработка классических приложений на C++" и запустите run.bat снова.
  echo.
)

if "%~1"=="" (
  cargo build --release -p brutal_editor
  if errorlevel 1 goto end
  start "" "target\release\editor.exe"
  exit /b
)

if /i "%~1"=="examples" goto menu

if not "%~1"=="" (
  if "%~2"=="" (
    cargo run --release --example %~1
  ) else (
    cargo run --release --features %~2 --example %~1
  )
  goto end
)


:menu
echo Brutal Engine. Выберите пример (первая сборка займёт несколько минут):
echo   1^) 2D: собирай монеты (WASD/стрелки^)
echo   2^) Игра "Звёздопад" с меню
echo   3^) 2D-физика (клик создаёт фигуры^)
echo   4^) 3D-сцена с тенями (WASD, Q/E, ПКМ^)
echo   5^) 3D-физика (пробел сбрасывает фигуры^)
echo   6^) 2D со звуком
echo   t^) Тесты движка
set /p choice=^> 
if "%choice%"=="1" cargo run --release --example sprites_2d
if "%choice%"=="2" cargo run --release --example menu_game
if "%choice%"=="3" cargo run --release --example physics_2d
if "%choice%"=="4" cargo run --release --example cubes_3d
if "%choice%"=="5" cargo run --release --features physics3d --example physics_3d
if "%choice%"=="6" cargo run --release --features audio --example sprites_2d
if /i "%choice%"=="t" cargo test

:end
echo.
pause
