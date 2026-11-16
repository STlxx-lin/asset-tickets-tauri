@echo off
REM Clippy wrapper: MSVC environment + the 1.90.0 cargo with the clippy subcommand.
REM (PATH's "Rust stable MSVC 1.88" is a full toolchain dir and shadows rustup.)
REM
REM NOTE: do NOT use cargo-clippy.exe here. That binary does not accept the
REM `clippy` subcommand NOR argument passthrough after `--`, so
REM `clippy90.cmd --all-targets -- -W clippy::pedantic` silently degrades to
REM a bare `cargo check` and reports zero warnings. Always go through
REM `cargo.exe clippy ...` so the lint flags actually reach rustc.
setlocal
if not defined VCVARS set "VCVARS=E:\VisualStudio\VC\Auxiliary\Build\vcvars64.bat"
call "%VCVARS%" >nul 2>&1
if errorlevel 1 (
  echo [clippy90] vcvars64.bat not found. Set VCVARS to its full path.
  exit /b 1
)
set "RUST90=%USERPROFILE%\.rustup\toolchains\1.90.0-x86_64-pc-windows-msvc\bin"
if not exist "%RUST90%\cargo.exe" (
  echo [clippy90] 1.90.0 toolchain not found at "%RUST90%"
  exit /b 1
)
set "PATH=%RUST90%;%PATH%"
"%RUST90%\cargo.exe" clippy %*
exit /b %ERRORLEVEL%
