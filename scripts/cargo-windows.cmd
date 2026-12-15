@echo off
setlocal EnableExtensions DisableDelayedExpansion
rem Keep MinGW's linker paths ASCII, even when the checkout contains Unicode.
pushd "%~dp0.." || exit /b 1
if not exist "target\tmp\" mkdir "target\tmp" || goto :failed
set "BUILD_ALIAS="
for %%D in (Y X W V U T S R) do (
    if not exist "%%D:\" (
        subst %%D: "%CD%\target" >nul 2>&1
        if not errorlevel 1 (
            set "BUILD_ALIAS=%%D:"
            goto :build
        )
    )
)
echo Could not map a temporary build path for MinGW. 1>&2
:failed
popd
exit /b 1

:build
set "CARGO_TARGET_DIR=%BUILD_ALIAS%\windows"
set "TEMP=%BUILD_ALIAS%\tmp"
set "TMP=%TEMP%"
rem rustc can canonicalize .rlib inputs back to their Unicode paths.
rem The LLVM linker supplied by rustup accepts them.
for /f "delims=" %%I in ('rustc --print sysroot') do set "LLD=%%I\lib\rustlib\x86_64-pc-windows-gnu\bin\gcc-ld"
if exist "%LLD%\ld.lld.exe" set "RUSTFLAGS=%RUSTFLAGS% -Clink-arg=-B%LLD% -Clink-arg=-fuse-ld=lld"
echo Building in "%CD%\target\windows"
cargo.exe %*
set "RESULT=%ERRORLEVEL%"
subst %BUILD_ALIAS% /D
popd
exit /b %RESULT%
