# Programma Windows per creare le chiavi e firmare gli aggiornamenti.
CC := x86_64-w64-mingw32-gcc
firma-universal-os.exe: firma.c ed25519.c ed25519.h firma.rc
	x86_64-w64-mingw32-windres firma.rc -O coff -o firma.res
	$(CC) -O2 -Wall -finput-charset=UTF-8 -static -s -mwindows -o $@ firma.c ed25519.c firma.res -lcomdlg32 -ladvapi32 -lgdi32
	rm -f firma.res
clean:
	rm -f firma-universal-os.exe firma.res
