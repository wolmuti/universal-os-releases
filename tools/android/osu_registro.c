// osu-registro: scrive in chiaro i messaggi dei programmi Android, con i secondi dall'accensione. Serve per le prove.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

enum { EVENTI = 2, STATISTICHE = 5, SICUREZZA = 6, TESTA = 11 };

int main(void) {
    static char b[8192], o[12000];
    struct sockaddr_un a = {AF_UNIX, "/dev/socket/logdw"};
    int s = socket(AF_UNIX, SOCK_DGRAM, 0);
    mkdir("/dev/socket", 0755);
    unlink(a.sun_path);
    if (bind(s, (void *)&a, sizeof a)) return perror("bind"), 1;
    chmod(a.sun_path, 0666);
    if (fork()) return 0;
    struct timespec t0, t;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    for (;;) {
        // Testa: registro (1), thread (2), ora (8); poi gravita', nome e testo.
        int n = recv(s, b, sizeof b - 1, 0);
        if (n < TESTA + 2 || b[0] == EVENTI || b[0] == STATISTICHE || b[0] == SICUREZZA) continue;
        b[n] = 0;
        uint16_t tid;
        memcpy(&tid, b + 1, 2);
        unsigned p = (unsigned char)b[TESTA];
        char *nome = b + TESTA + 1, *m = nome + strlen(nome) + 1;
        clock_gettime(CLOCK_MONOTONIC, &t);
        double sec = (t.tv_sec - t0.tv_sec) + (t.tv_nsec - t0.tv_nsec) / 1e9;
        int k = snprintf(o, sizeof o, "%6.1f %c %d %s: %.3000s\n", sec, "??VDIWEFS"[p < 9 ? p : 0], tid, nome, m < b + n ? m : "");
        if (write(1, o, k) < 0) return 1;
    }
}
