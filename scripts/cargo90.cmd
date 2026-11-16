@echo off
REM Build wrapper: MSVC environment + rustup proxy cargo.
REM "Rust stable MSVC 1.88" on PATH is a full toolchain dir (not a rustup proxy).
REM cargo itself honors .cargo/config.toml and picks 1.90, but the rustc it spawns
REM still resolves through PATH to 1.88. Put the 1.90 bin dir first so both agree.
setlocal
if not defined VCVARS set "VCVARS=E:\VisualStudio\VC\Auxiliary\Build\vcvars64.bat"
call "%VCVARS%" >nul 2>&1
if errorlevel 1 (
  echo [cargo90] vcvars64.bat not found. Set VCVARS to its full path.
  exit /b 1
)
set "RUST90=%USERPROFILE%\.rustup\toolchains\1.90.0-x86_64-pc-windows-msvc\bin"
if not exist "%RUST90%\rustc.exe" (
  echo [cargo90] 1.90.0 toolchain not found at "%RUST90%"
  exit /b 1
)
set "PATH=%RUST90%;%PATH%"
"%RUST90%\cargo.exe" %*
exit /b %ERRORLEVEL%
