@echo off
rem Sets this checkout up on this PC: checks it, installs the Rust toolchain and the Visual Studio C++ build
rem tools if they are missing, writes victory.toml, installs the asset-policy git hook and builds victory.exe.
rem   Install-Local.cmd -GameDir "D:\Games\MyDump" -Dlss
rem   Install-Local.cmd -CheckOnly
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\install-local.ps1" %*
echo.
pause
