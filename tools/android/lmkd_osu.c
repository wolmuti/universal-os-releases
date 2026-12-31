// Al posto di lmkd: ascolta ActivityManager e gli risponde. La memoria la gestisce il nostro nucleo.
#include <arpa/inet.h>
#include <poll.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <unistd.h>
int main(void) {
    const char *s = getenv("ANDROID_SOCKET_lmkd");
    if (!s) return 1;
    int l = atoi(s), n = 1;
    if (listen(l, 8)) return 1;
    struct pollfd p[16] = {{l, POLLIN, 0}};
    for (;;) {
        if (poll(p, n, -1) < 0) continue;
        if (p[0].revents && n < 16) {
            int c = accept(l, 0, 0);
            if (c >= 0) p[n++] = (struct pollfd){c, POLLIN, 0};
        }
        for (int i = 1; i < n; i++) {
            if (!p[i].revents) continue;
            uint32_t b[64], r[2];
            ssize_t k = recv(p[i].fd, b, sizeof b, 0);
            if (k <= 0) {
                close(p[i].fd);
                p[i--] = p[--n];
                continue;
            }
            // 4: quanti processi chiusi (nessuno); 7: impostazioni rilette.
            uint32_t c = ntohl(b[0]);
            if (k >= 4 && (c == 4 || c == 7)) {
                r[0] = b[0];
                r[1] = 0;
                send(p[i].fd, r, 8, MSG_NOSIGNAL);
            }
        }
    }
}
