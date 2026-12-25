// Servizio audio a 64 bit: quello delle immagini e' solo a 32.
#include <stddef.h>
extern void cfg(size_t, _Bool) __asm__("_ZN7android8hardware22configureRpcThreadpoolEmb");
extern void join(void) __asm__("_ZN7android8hardware17joinRpcThreadpoolEv");
extern int reg(const void *, const void *, const void *) __asm__("_ZN7android8hardware40registerPassthroughServiceImplementationERKNSt3__112basic_stringIcNS1_11char_traitsIcEENS1_9allocatorIcEEEES9_S9_");
extern size_t strlen(const char *);
// std::string di libc++ (forma lunga): capienza con il bit basso acceso, lunghezza, dati.
struct str { size_t cap, len; const char *p; };
static struct str S(const char *s) { size_t n = strlen(s); return (struct str){(n + 16) & ~15UL | 1, n, s}; }
int main(void) {
    cfg(16, 1);
    static const char *l[] = {"android.hardware.audio@4.0::IDevicesFactory", "android.hardware.audio.effect@4.0::IEffectsFactory"};
    for (int i = 0; i < 2; i++) {
        struct str a = S(l[i]), n = S("default");
        reg(&a, &a, &n);
    }
    join();
    return 1;
}
