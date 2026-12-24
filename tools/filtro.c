// Filtro per i programmi x86: rende assoluti gli indirizzi delle chiamate (E8/E9), cosi' le
// chiamate alla stessa funzione diventano uguali e si comprimono meglio. Il contrario sta in
// kernel/src/image.rs (unfilter). Lo compila e lo usa tools/mkapp.py.
#include <stdint.h>
#include <string.h>
void filtro(uint8_t *b, long n) {
    for (long i = 0; i + 5 <= n;) {
        if ((b[i] & 0xFE) != 0xE8) {
            i++;
            continue;
        }
        // Si avanza sempre di 5, anche senza toccare nulla: cosi' il contrario fa gli stessi passi.
        if (b[i + 4] == 0 || b[i + 4] == 0xFF) {
            int32_t v;
            memcpy(&v, b + i + 1, 4);
            v = (int32_t)((uint32_t)(v + (int32_t)i) << 7) >> 7;
            memcpy(b + i + 1, &v, 4);
        }
        i += 5;
    }
}
