# Livello Windows di OS Universale: una sola libreria per architettura.
# Servono x86_64-w64-mingw32-gcc e i686-w64-mingw32-gcc.
SRC := $(wildcard src/*.c)
C := -std=gnu11 -O2 -w -Werror=implicit-function-declaration -ffreestanding -fno-builtin -fno-stack-protector -fno-ident -mno-stack-arg-probe -fno-strict-aliasing -D_KERNEL32_ -D_USER32_ -D_GDI32_ -D_ADVAPI32_ -D_SHELL32_ -D_COMDLG32_ -D_WINMM_ -DWINBASEAPI= -DWINUSERAPI= -DWINGDIAPI= -DWINADVAPI= -DWINSHELLAPI= -DWINCOMMCTRLAPI= -DWINCOMMDLGAPI= -DNTSYSAPI= -D_CRTIMP= -DWINSOCK_API_LINKAGE= -DWINMMAPI= -DWINSPOOLAPI= -DDECLSPEC_IMPORT=
L := -nostdlib -shared -s -Wl,--export-all-symbols -Wl,--kill-at -Wl,--file-alignment,4096 -Wl,--section-alignment,4096 -Wl,--no-insert-timestamp -Wl,--disable-dynamicbase -Wl,--exclude-libs,ALL

all: out/osu64.dll out/osu32.dll
out/o64/%.o: src/%.c src/osu.h src/gui.h
	@mkdir -p $(@D)
	x86_64-w64-mingw32-gcc $(C) -c $< -o $@
out/o32/%.o: src/%.c src/osu.h src/gui.h
	@mkdir -p $(@D)
	i686-w64-mingw32-gcc $(C) -msse2 -mfpmath=sse -mstackrealign -c $< -o $@
out/osu64.dll: $(SRC:src/%.c=out/o64/%.o)
	x86_64-w64-mingw32-gcc $(L) -Wl,--image-base,0x6fff00000000 -Wl,-e,osu_entry -o $@ $^ -lgcc
out/osu32.dll: $(SRC:src/%.c=out/o32/%.o)
	i686-w64-mingw32-gcc $(L) -Wl,--image-base,0x7a000000 -Wl,-e,_osu_entry -o $@ $^ -lgcc
clean:
	rm -rf out
.PHONY: all clean
