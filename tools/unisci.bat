@echo off
cd /d "%~dp0"
set ISO=os-universale-0.6.0.iso
for %%P in (1 2 3) do if not exist "%ISO%.parte%%P" (
  echo Manca il file %ISO%.parte%%P: mettilo in questa cartella e riprova.
  pause
  exit /b 1
)
echo Unisco le tre parti, attendi...
copy /b "%ISO%.parte1"+"%ISO%.parte2"+"%ISO%.parte3" "%ISO%" >nul
echo Controllo il risultato...
certutil -hashfile "%ISO%" SHA256 | find /i "c4bd7fe0bbd916e1221096b79ebb56d32bdbef7d86f68f3e841c57711a796e70" >nul
if errorlevel 1 (
  echo ERRORE: il file non e' corretto. Scarica di nuovo le tre parti.
) else (
  echo Fatto: %ISO% e' pronto. Le tre parti si possono cancellare.
)
pause
