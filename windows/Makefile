# Costruisce il livello Windows di Wolmuti OS: una DLL per i programmi a 64 bit e una per quelli a 32 bit.
CC64 = x86_64-w64-mingw32-gcc
CC32 = i686-w64-mingw32-gcc
VUOTE = WINBASEAPI WINUSERAPI WINGDIAPI WINADVAPI WINSHELLAPI WINCOMMCTRLAPI WINCOMMDLGAPI NTSYSAPI _CRTIMP WINSOCK_API_LINKAGE WINMMAPI WINSPOOLAPI DECLSPEC_IMPORT
NOI = _KERNEL32_ _USER32_ _GDI32_ _ADVAPI32_ _SHELL32_ _COMDLG32_ _WINMM_
CFLAGS = -std=gnu11 -O2 -ffreestanding -fno-builtin -fno-stack-protector -fno-ident -mno-stack-arg-probe -fno-strict-aliasing \
	-Wno-attributes -Wno-pointer-sign -Wno-incompatible-pointer-types -Wno-builtin-declaration-mismatch -Werror=implicit-function-declaration \
	$(NOI:%=-D%) $(VUOTE:%=-D%=)
LDFLAGS = -nostdlib -shared -s -Wl,--export-all-symbols -Wl,--kill-at -Wl,--file-alignment,4096 -Wl,--section-alignment,4096 \
	-Wl,--no-insert-timestamp -Wl,--disable-dynamicbase -Wl,--exclude-libs,ALL
SRC = $(notdir $(wildcard src/*.c))
O64 = $(SRC:%.c=out/o64/%.o)
O32 = $(SRC:%.c=out/o32/%.o)

# Programmi per ARM a 64 bit (girano nel traduttore qemu): la stessa libreria, compilata con clang.
CCA = clang --target=aarch64-w64-windows-gnu -isystem /usr/share/mingw-w64/include
OA = $(SRC:%.c=out/oa/%.o)

all: out/lingue_c.h out/osu64.dll out/osu32.dll out/bloccnote.exe out/osuarm.dll out/avvia_arm
# Francese, portoghese e spagnolo dei nostri testi.
out/lingue_c.h: ../tools/lingue.py $(wildcard ../tools/lingue/*.txt programmi/*.c src/*.c) | out/o64
	python3 ../tools/lingue.py c $@
out/o64/draw.o out/o32/draw.o out/oa/draw.o out/bloccnote.exe: out/lingue_c.h
out/o64/user.o out/o32/user.o out/oa/user.o: src/tastiere.h
out/o64/dw.o out/o32/dw.o: src/dw_vuoti.h
out/o64/load.o out/o32/load.o: src/riserva.h
out/o64/%.o: src/%.c src/osu.h src/gui.h | out/o64
	$(CC64) $(CFLAGS) -c $< -o $@
out/o32/%.o: src/%.c src/osu.h src/gui.h | out/o32
	$(CC32) $(CFLAGS) -msse2 -mfpmath=sse -mstackrealign -c $< -o $@
out/osu64.dll: $(O64)
	$(CC64) $(LDFLAGS) -Wl,--image-base,0x6fff00000000 -Wl,-e,osu_entry -Wl,-Map,out/osu64.map -o $@ $^ -lgcc
out/osu32.dll: $(O32)
	$(CC32) $(LDFLAGS) -Wl,--image-base,0x7a000000 -Wl,-e,_osu_entry -Wl,-Map,out/osu32.map -o $@ $^ -lgcc
out/oa/dw.o: src/dw_vuoti.h
out/oa/load.o: src/riserva.h
out/oa/%.o: src/%.c src/osu.h src/gui.h src/arm_sys.h src/arm_seh.h src/arm_mat.h | out/oa
	$(CCA) $(filter-out -mno-stack-arg-probe -Wno-%,$(CFLAGS)) -funwind-tables -w -c $< -o $@
out/osuarm.dll: $(OA)
	$(CCA) -fuse-ld=lld -nostdlib -shared -s -Wl,--export-all-symbols -Wl,--kill-at -Wl,--file-alignment=4096 -Wl,--section-alignment=4096 -Wl,--no-insert-timestamp -Wl,--disable-dynamicbase -Wl,--image-base=0x6fff00000000 -Wl,-e,osu_entry -Wl,-Map=out/osuarm.map -o $@ $^ 2>&1 | grep -v "/align specified" || true
	test -s $@
out/avvia_arm: avvia_arm.c | out/oa
	aarch64-linux-gnu-gcc -O2 -ffreestanding -fno-builtin -fno-stack-protector -nostdlib -static -s -Wl,--build-id=none -o $@ $<
# Programmi Windows nostri, compilati come qualunque programma Windows.
out/bloccnote.exe: programmi/bloccnote.c ../tools/firma/firma.rc | out/o64
	x86_64-w64-mingw32-windres -I../tools/firma ../tools/firma/firma.rc -O coff -o out/o64/bloccnote.res
	$(CC64) -O2 -Wall -finput-charset=UTF-8 -municode -static -s -mwindows -Wl,--no-insert-timestamp -o $@ $< out/o64/bloccnote.res -lcomdlg32 -lgdi32
out/o64 out/o32 out/oa:
	mkdir -p $@
clean:
	rm -rf out
.PHONY: all clean
