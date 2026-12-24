@echo off
cd /d "%~dp0"
set ISO=universal-os-0.7.0.iso
for %%P in (1 2 3) do if not exist "%ISO%.parte%%P" (
  echo Manca il file %ISO%.parte%%P: mettilo in questa cartella e riprova.
  echo File %ISO%.parte%%P is missing: put it in this folder and try again.
  pause
  exit /b 1
)
echo Unisco le tre parti, attendi... / Joining the three parts, please wait...
copy /b "%ISO%.parte1"+"%ISO%.parte2"+"%ISO%.parte3" "%ISO%" >nul
echo Controllo il risultato... / Checking the result...
certutil -hashfile "%ISO%" SHA256 | find /i "66b851a6dc96022041e355ad0193fa1fa5fb2f96915259fe2f7bd11036977452" >nul
if errorlevel 1 (
  echo ERRORE: il file non e' corretto. Scarica di nuovo le tre parti.
  echo ERROR: the file is not correct. Download the three parts again.
) else (
  echo Fatto: %ISO% e' pronto. Le tre parti si possono cancellare.
  echo Done: %ISO% is ready. The three parts can be deleted.
)
pause
