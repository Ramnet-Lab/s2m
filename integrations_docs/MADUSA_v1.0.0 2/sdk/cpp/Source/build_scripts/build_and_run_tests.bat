@echo off
setlocal EnableDelayedExpansion

REM Set Tes Directory
set TEST_DIR=sdk\cpp\test

REM Collect all .cpp files in test directory
set TEST_SOURCES=

for /r "%TEST_DIR%" %%f in (*.cpp) do (
	set TEST_SOURCES=!TEST_SOURCES! "%%f"
)

REM Compile and link
cl ^
 /std:c++17 /EHsc ^
 /I sdk\cpp\src ^
 /I sdk\cpp\third_party ^
 /I sdk\cpp\third_party\asio\asio\include ^
 /I sdk\cpp\third_party\websocketpp ^
 /I sdk\cpp\third_party\openssl\include ^
 %TEST_SOURCES% ^
 /Fe:sdk\cpp\test\unit_tests.exe ^
 /link /LIBPATH:sdk\cpp\third_party\openssl\win64\lib libssl.lib libcrypto.lib ws2_32.lib crypt32.lib


 IF ERRORLEVEL 1 (
	echo .
	echo Build failed. Tests not run.
	exit /b 1
)

	echo .
	echo Build succeeded. Runing tests...

REM Run tests
sdk\cpp\test\unit_tests.exe

 endlocal