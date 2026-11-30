@echo off
REM ============================================================
REM build.bat - Build client_example_main.exe into the dist folder
REM Requires: Run from "x64 Native Tools Command Prompt for VS"
REM ============================================================

REM Check that cl.exe is available in the environment
where cl >nul 2>&1
if errorlevel 1 (
  echo Error: cl.exe not found. Please run this script from the "x64 Native Tools Command Prompt for VS".
  exit /b 1
)

REM Ensure the output directory exists
if not exist "sdk\cpp\src\dist" (
  echo Creating output directory: sdk\cpp\src\dist
  mkdir "sdk\cpp\src\dist"
)

REM Compile and link:
REM - /std:c++17    : Use C++17 standard
REM - /EHsc         : Enable C++ exceptions (synchronous)
REM - /I            : Include directories for headers
REM - /Fe           : Set output executable path
REM - /link         : Pass options and libraries to the linker
REM - /LIBPATH      : Directory containing OpenSSL libraries
REM - Libraries     : libssl.lib, libcrypto.lib, ws2_32.lib, crypt32.lib
cl /nologo /std:c++17 /EHsc ^
  /I "sdk\cpp\src" ^
  /I "sdk\cpp\third_party" ^
  /I "sdk\cpp\third_party\asio\asio\include" ^
  /I "sdk\cpp\third_party\websocketpp" ^
  /I "sdk\cpp\third_party\openssl\include" ^
  "sdk\cpp\src\client_example_main.cpp" ^
  /Fe:"sdk\cpp\src\dist\client_example_main.exe" ^
  /link /LIBPATH:"sdk\cpp\third_party\openssl\win64\lib" libssl.lib libcrypto.lib ws2_32.lib crypt32.lib

REM Report build result
if errorlevel 1 (
  echo Build failed.
  exit /b %errorlevel%
) else (
  echo Build succeeded: sdk\cpp\src\dist\client_example_main.exe
)