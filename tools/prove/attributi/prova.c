// gcc -fsanitize=address,undefined -w prova.c ../../mac/attributi.c -o /tmp/pa && /tmp/pa
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <errno.h>
#include <unistd.h>
#include <fcntl.h>
#include <stdint.h>
long m_getxattr(const char *, const char *, void *, size_t, uint32_t, int), m_listxattr(const char *, char *, size_t, int), m_fgetxattr(int, const char *, void *, size_t, uint32_t, int); int m_setxattr(const char *, const char *, const void *, size_t, uint32_t, int), m_removexattr(const char *, const char *, int), m_rename_a(const char *, const char *), m_unlink_a(const char *);
void attributi_copia(const char *, const char *);
#define V(x) do { if (!(x)) { printf("NO riga %d: %s (errno %d)\n", __LINE__, #x, errno); male = 1; } } while (0)
int main() {
    int male = 0; char d[] = "/tmp/attrXXXXXX", b[70000], g[70000]; chdir(mkdtemp(d)); close(open("a", O_CREAT | O_WRONLY, 0644));
    V(m_getxattr("a", "x", 0, 0, 0, 0) == -1 && errno == ENODATA); V(m_listxattr("a", 0, 0, 0) == 0); V(m_getxattr("manca", "x", 0, 0, 0, 0) == -1 && errno == ENOENT);
    for (int i = 0; i < sizeof g; i++) g[i] = rand();
    V(!m_setxattr("a", "net_uno", "ciao", 4, 0, 0)); V(!m_setxattr("a", "net_grande", g, sizeof g, 0, 0)); V(!m_setxattr("a", "vuoto", "", 0, 0, 0)); V(!m_setxattr("a", "com.apple.FinderInfo", g, 32, 0, 0)); V(!m_setxattr("a", "com.apple.ResourceFork", g, 1000, 0, 0));
    V(m_getxattr("a", "net_uno", b, 100, 0, 0) == 4 && !memcmp(b, "ciao", 4)); V(m_getxattr("a", "net_grande", b, sizeof b, 0, 0) == sizeof g && !memcmp(b, g, sizeof g)); V(m_getxattr("a", "vuoto", b, 9, 0, 0) == 0);
    V(m_getxattr("a", "com.apple.FinderInfo", b, 32, 0, 0) == 32 && !memcmp(b, g, 32)); V(m_getxattr("a", "com.apple.ResourceFork", b, 100, 900, 0) == 100 && !memcmp(b, g + 900, 100));
    V(m_getxattr("a", "net_uno", b, 2, 0, 0) == -1 && errno == ERANGE); V(m_setxattr("a", "net_uno", "x", 1, 0, 2) == -1 && errno == EEXIST); V(m_setxattr("a", "no", "x", 1, 0, 4) == -1 && errno == ENODATA);
    V(!m_setxattr("a", "net_uno", "ciao a tutti", 12, 0, 0)); V(m_getxattr("a", "net_uno", b, 100, 0, 0) == 12); long n = m_listxattr("a", b, sizeof b, 0); V(n == 8 + 11 + 6 + 21 + 23);
    int f = open("a", O_RDONLY); V(m_fgetxattr(f, "net_uno", b, 100, 0, 0) == 12); close(f);
    system("cp ._a c1"); V(!m_rename_a("a", "b")); V(access("._a", 0)); V(m_getxattr("b", "net_uno", 0, 0, 0, 0) == 12);
    close(open("c", O_CREAT | O_WRONLY, 0644)); attributi_copia("b", "c"); V(m_getxattr("c", "net_grande", 0, 0, 0, 0) == sizeof g);
    V(!m_removexattr("c", "net_uno", 0)); V(m_getxattr("c", "net_uno", 0, 0, 0, 0) == -1); V(!m_unlink_a("c") && access("._c", 0));
    // file compagni rovinati: nessuna lettura fuori posto
    for (int i = 0; i < 4000; i++) { if (!i) system("cp c1 ._b"); int q = open("c1", O_RDONLY); int k = read(q, b, sizeof b); close(q); for (int j = 0; j < 4; j++) b[rand() % 200] = rand(); q = open("._b", O_WRONLY | O_TRUNC); write(q, b, i % 7 ? k : rand() % 300); close(q); m_listxattr("b", 0, 0, 0); m_getxattr("b", "net_uno", 0, 0, 0, 0); }
    system("cp c1 /tmp/prova-appledouble"); puts(male ? "ERRORI" : "TUTTO BENE"); return male;
}
