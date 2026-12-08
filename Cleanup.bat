@echo off
rem Deletes the build caches of the receiver and of tools\mirrortest.
rem
rem   Cleanup.bat        keeps each built exe, its settings.ini and its logs folder
rem   Cleanup.bat /all   deletes the target folders completely, exe and logs included
rem
rem Everything deleted here is rebuilt by "cargo build --release".
setlocal
cd /d "%~dp0"

set "MODE=keep"
if /i "%~1"=="/all" set "MODE=all"

call :clean "target" "airplay-windows.exe"
call :clean "tools\mirrortest\target" "mirrortest.exe"

echo.
if "%MODE%"=="all" (
    echo Done. Run "cargo build --release" to build the exe again.
) else (
    echo Done. Kept the exe, settings.ini and logs in target\release.
)
endlocal
exit /b 0

rem :clean <target folder> <exe name>
:clean
set "FOLDER=%~1"
if not exist "%FOLDER%\" (
    echo %FOLDER%: nothing to clean
    goto :eof
)
if "%MODE%"=="all" (
    rd /s /q "%FOLDER%"
    if exist "%FOLDER%\" (
        echo %FOLDER%: some files are in use. Close airplay-windows or mirrortest and try again.
    ) else (
        echo %FOLDER%: deleted
    )
    goto :eof
)

rem Everything beside release\, such as debug\, and the files at the top of target\.
for /d %%D in ("%FOLDER%\*") do if /i not "%%~nxD"=="release" rd /s /q "%%D"
for %%F in ("%FOLDER%\*") do del /f /q "%%F"

rem Inside release\: everything except the exe, settings.ini and logs\.
if exist "%FOLDER%\release\" (
    for /d %%D in ("%FOLDER%\release\*") do if /i not "%%~nxD"=="logs" rd /s /q "%%D"
    for %%F in ("%FOLDER%\release\*") do (
        if /i not "%%~nxF"=="%~2" if /i not "%%~nxF"=="settings.ini" del /f /q "%%F"
    )
)
echo %FOLDER%: build cache deleted
goto :eof
