// Rete: indirizzi, opzioni e messaggi di macOS sopra quelli di Linux.
#include "osu-mac.h"
#include <arpa/inet.h>
#include <ifaddrs.h>
#include <net/if.h>
#include <netdb.h>
#include <netinet/tcp.h>
#include <sys/sendfile.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/un.h>

static int af_l(int a) { return a == 30 ? AF_INET6 : a; }
static int af_m(int a) { return a == AF_INET6 ? 30 : a; }
// macOS: un byte di lunghezza e uno di famiglia; Linux: due byte di famiglia.
static socklen_t a_l(const void *m, socklen_t n, struct sockaddr_storage *s) {
    memset(s, 0, sizeof *s); if (!m || n < 2) return 0;
    if (n > sizeof *s) n = sizeof *s;
    memcpy(s, m, n); s->ss_family = af_l(((u8 *)m)[1]); return n;
}
static void a_m(const struct sockaddr_storage *s, socklen_t n, void *m, socklen_t *mn) {
    if (!m || !mn) return;
    u8 b[sizeof *s]; memcpy(b, s, sizeof b); b[0] = n; b[1] = n ? af_m(s->ss_family) : 0; memcpy(m, b, n < *mn ? n : *mn); *mn = n;
}
static int m_socket(int f, int t, int p) { return socket(af_l(f), t, p); }
static int m_socketpair(int f, int t, int p, int *v) { return socketpair(af_l(f), t, p, v); }
static int m_bind(int fd, const void *a, socklen_t n) { struct sockaddr_storage s; n = a_l(a, n, &s); return bind(fd, (void *)&s, n); }
static int m_connect(int fd, const void *a, socklen_t n) { struct sockaddr_storage s; n = a_l(a, n, &s); return connect(fd, (void *)&s, n); }
static int m_accept(int fd, void *a, socklen_t *an) { struct sockaddr_storage s; socklen_t n = sizeof s; int r = accept(fd, (void *)&s, &n); if (r >= 0) a_m(&s, n, a, an); return r; }
static int m_getsockname(int fd, void *a, socklen_t *an) { struct sockaddr_storage s; socklen_t n = sizeof s; int r = getsockname(fd, (void *)&s, &n); if (!r) a_m(&s, n, a, an); return r; }
static int m_getpeername(int fd, void *a, socklen_t *an) { struct sockaddr_storage s; socklen_t n = sizeof s; int r = getpeername(fd, (void *)&s, &n); if (!r) a_m(&s, n, a, an); return r; }
static int ms_l(int f) { return (f & 7) | (f & 0x40 ? MSG_WAITALL : 0) | (f & 0x80 ? MSG_DONTWAIT : 0) | (f & 0x80000 ? MSG_NOSIGNAL : 0); }
static ssize_t m_send(int fd, const void *b, size_t n, int f) { return send(fd, b, n, ms_l(f)); }
static ssize_t m_recv(int fd, void *b, size_t n, int f) { return recv(fd, b, n, ms_l(f)); }
static ssize_t m_sendto(int fd, const void *b, size_t n, int f, const void *a, socklen_t an) { struct sockaddr_storage s; an = a_l(a, an, &s); return sendto(fd, b, n, ms_l(f), an ? (void *)&s : 0, an); }
static ssize_t m_recvfrom(int fd, void *b, size_t n, int f, void *a, socklen_t *an) { struct sockaddr_storage s; socklen_t k = sizeof s; ssize_t r = recvfrom(fd, b, n, ms_l(f), (void *)&s, &k); if (r >= 0) a_m(&s, k, a, an); return r; }

struct m_msghdr { void *name; u32 namelen; struct iovec *iov; int iovlen; void *ctl; u32 ctllen; int flags; };
struct m_cmsg { u32 len; int level, type; };
static ssize_t m_sendmsg(int fd, const struct m_msghdr *m, int f) {
    struct sockaddr_storage s; char c[1024] __attribute__((aligned(16))) = { 0 }; struct msghdr l = { 0 };
    socklen_t n = a_l(m->name, m->namelen, &s); if (n) { l.msg_name = &s; l.msg_namelen = n; }
    l.msg_iov = m->iov; l.msg_iovlen = m->iovlen; size_t used = 0;
    for (u32 o = 0; m->ctl && o + 12 <= m->ctllen;) {
        struct m_cmsg *h = (void *)((char *)m->ctl + o); if (h->len < 12 || o + h->len > m->ctllen) break;
        size_t d = h->len - 12; if (used + CMSG_SPACE(d) > sizeof c) break;
        if (h->level == 0xFFFF && h->type == 1) { struct cmsghdr *k = (void *)(c + used); k->cmsg_len = CMSG_LEN(d); k->cmsg_level = SOL_SOCKET; k->cmsg_type = SCM_RIGHTS; memcpy(CMSG_DATA(k), h + 1, d); used += CMSG_SPACE(d); }
        o += (h->len + 3) & ~3u;
    }
    if (used) { l.msg_control = c; l.msg_controllen = used; }
    return sendmsg(fd, &l, ms_l(f));
}
static ssize_t m_recvmsg(int fd, struct m_msghdr *m, int f) {
    struct sockaddr_storage s; char c[1024] __attribute__((aligned(16))); struct msghdr l = { 0 };
    if (m->name) { l.msg_name = &s; l.msg_namelen = sizeof s; }
    l.msg_iov = m->iov; l.msg_iovlen = m->iovlen; if (m->ctl) { l.msg_control = c; l.msg_controllen = sizeof c; }
    ssize_t r = recvmsg(fd, &l, ms_l(f)); if (r < 0) return r;
    if (m->name) a_m(&s, l.msg_namelen, m->name, &m->namelen);
    u32 used = 0;
    for (struct cmsghdr *k = m->ctl ? CMSG_FIRSTHDR(&l) : 0; k; k = CMSG_NXTHDR(&l, k)) {
        size_t d = k->cmsg_len - CMSG_LEN(0); if (k->cmsg_level != SOL_SOCKET || k->cmsg_type != SCM_RIGHTS || used + 12 + d > m->ctllen) continue;
        struct m_cmsg *h = (void *)((char *)m->ctl + used); h->len = 12 + d; h->level = 0xFFFF; h->type = 1; memcpy(h + 1, CMSG_DATA(k), d); used += (12 + d + 3) & ~3u;
    }
    m->ctllen = used; m->flags = (l.msg_flags & MSG_TRUNC ? 0x10 : 0) | (l.msg_flags & MSG_CTRUNC ? 0x20 : 0); return r;
}

// Opzioni: livello e nome. -1 = si ignora, -2 = non esiste.
static int opz(int *lv, int n) {
    if (*lv == 0xFFFF) {
        *lv = SOL_SOCKET;
        switch (n) { case 4: return SO_REUSEADDR; case 8: return SO_KEEPALIVE; case 0x10: return SO_DONTROUTE; case 0x20: return SO_BROADCAST; case 0x80: case 0x1080: return SO_LINGER; case 0x100: return SO_OOBINLINE; case 0x200: return SO_REUSEPORT; case 0x1001: return SO_SNDBUF; case 0x1002: return SO_RCVBUF; case 0x1005: return SO_SNDTIMEO; case 0x1006: return SO_RCVTIMEO; case 0x1007: return SO_ERROR; case 0x1008: return SO_TYPE; case 2: return SO_ACCEPTCONN; case 0x1022: return -1; }
        return -2;
    }
    if (*lv == 6) switch (n) { case 1: return TCP_NODELAY; case 0x10: return TCP_KEEPIDLE; case 0x101: return TCP_KEEPINTVL; case 0x102: return TCP_KEEPCNT; case 0x20: return -1; case 4: return TCP_CORK; default: return -2; }
    if (*lv == 0) switch (n) { case 3: return IP_TOS; case 4: return IP_TTL; case 9: return IP_MULTICAST_IF; case 10: return IP_MULTICAST_TTL; case 11: return IP_MULTICAST_LOOP; case 12: return IP_ADD_MEMBERSHIP; case 13: return IP_DROP_MEMBERSHIP; default: return -2; }
    if (*lv == 41) switch (n) { case 27: return IPV6_V6ONLY; case 4: return IPV6_UNICAST_HOPS; case 9: return IPV6_MULTICAST_IF; case 10: return IPV6_MULTICAST_HOPS; case 11: return IPV6_MULTICAST_LOOP; case 12: return IPV6_ADD_MEMBERSHIP; case 13: return IPV6_DROP_MEMBERSHIP; default: return -2; }
    return -2;
}
static int m_setsockopt(int fd, int lv, int n, const void *v, socklen_t l) {
    int o = opz(&lv, n); if (o == -1) return 0; if (o == -2) return errno = ENOPROTOOPT, -1;
    if (lv == SOL_SOCKET && (o == SO_SNDTIMEO || o == SO_RCVTIMEO) && l >= 12) { struct timeval t = { *(long *)v, ((int *)v)[2] }; return setsockopt(fd, lv, o, &t, sizeof t); }
    return setsockopt(fd, lv, o, v, l);
}
static int m_getsockopt(int fd, int lv, int n, void *v, socklen_t *l) {
    int o = opz(&lv, n); if (o < 0) return errno = ENOPROTOOPT, -1;
    int r = getsockopt(fd, lv, o, v, l); if (!r && lv == SOL_SOCKET && o == SO_ERROR) *(int *)v = l2m(*(int *)v); return r;
}
static int m_sendfile(int from, int to, off_t off, off_t *len, void *hdr, int fl) {
    (void)hdr; (void)fl; off_t left = *len ? *len : 1L << 62, done = 0;
    while (left > 0) { ssize_t r = sendfile(to, from, &off, left > 1 << 30 ? 1 << 30 : left); if (r < 0) { *len = done; return -1; } if (!r) break; done += r; left -= r; }
    *len = done; return 0;
}

struct m_ai { int flags, family, type, proto; u32 len; char *canon; void *addr; struct m_ai *next; };
static int eai(int e) { switch (e) { case 0: return 0; case EAI_AGAIN: return 2; case EAI_BADFLAGS: return 3; case EAI_FAIL: return 4; case EAI_FAMILY: return 5; case EAI_MEMORY: return 6; case EAI_NONAME: case EAI_NODATA: return 8; case EAI_SERVICE: return 9; case EAI_SOCKTYPE: return 10; case EAI_SYSTEM: return 11; } return 4; }
static int m_getaddrinfo(const char *h, const char *s, const struct m_ai *q, struct m_ai **out) {
    struct addrinfo a = { 0 }, *r;
    if (q) { a.ai_flags = (q->flags & 7) | (q->flags & 0x1000 ? AI_NUMERICSERV : 0) | (q->flags & 0x400 ? AI_ADDRCONFIG : 0) | (q->flags & 0x800 ? AI_V4MAPPED : 0); a.ai_family = af_l(q->family); a.ai_socktype = q->type; a.ai_protocol = q->proto; }
    int e = getaddrinfo(h, s, q ? &a : 0, &r); if (e) return eai(e);
    struct m_ai **p = out; *out = 0;
    for (struct addrinfo *i = r; i; i = i->ai_next) {
        struct m_ai *m = calloc(1, sizeof *m + 128); *m = (struct m_ai){ i->ai_flags & 7, af_m(i->ai_family), i->ai_socktype, i->ai_protocol, i->ai_addrlen, i->ai_canonname ? strdup(i->ai_canonname) : 0, m + 1, 0 };
        socklen_t n = 128; a_m((void *)i->ai_addr, i->ai_addrlen, m->addr, &n); *p = m; p = &m->next;
    }
    freeaddrinfo(r); return 0;
}
static void m_freeaddrinfo(struct m_ai *a) { while (a) { struct m_ai *n = a->next; free(a->canon); free(a); a = n; } }
static const char *m_gai(int e) { return e == 8 ? "nodename nor servname provided, or not known" : e == 2 ? "Temporary failure in name resolution" : "Name resolution error"; }
static int m_getnameinfo(const void *a, socklen_t n, char *h, socklen_t hn, char *s, socklen_t sn, int f) {
    struct sockaddr_storage x; n = a_l(a, n, &x);
    return eai(getnameinfo((void *)&x, n, h, hn, s, sn, (f & 1 ? NI_NOFQDN : 0) | (f & 2 ? NI_NUMERICHOST : 0) | (f & 4 ? NI_NAMEREQD : 0) | (f & 8 ? NI_NUMERICSERV : 0) | (f & 16 ? NI_DGRAM : 0)));
}
static int m_pton(int f, const char *s, void *d) { return inet_pton(af_l(f), s, d); }
static const char *m_ntop(int f, const void *s, char *d, socklen_t n) { return inet_ntop(af_l(f), s, d, n); }

struct m_if { struct m_if *next; char *name; u32 flags; void *addr, *mask, *dst, *data; };
static void *copia(struct sockaddr *s) { if (!s || (s->sa_family != AF_INET && s->sa_family != AF_INET6)) return 0; u8 *b = calloc(1, 128); socklen_t n = 128; struct sockaddr_storage x = { 0 }; socklen_t k = s->sa_family == AF_INET ? 16 : 28; memcpy(&x, s, k); a_m(&x, k, b, &n); return b; }
static int m_getifaddrs(struct m_if **out) {
    struct ifaddrs *r; if (getifaddrs(&r)) return -1;
    struct m_if **p = out; *out = 0;
    for (struct ifaddrs *i = r; i; i = i->ifa_next) { void *a = copia(i->ifa_addr); if (!a) continue; struct m_if *m = calloc(1, sizeof *m); m->name = strdup(i->ifa_name); m->flags = (i->ifa_flags & 0x1F) | (i->ifa_flags & IFF_RUNNING ? 0x40 : 0) | (i->ifa_flags & IFF_MULTICAST ? 0x8000 : 0); m->addr = a; m->mask = copia(i->ifa_netmask); *p = m; p = &m->next; }
    freeifaddrs(r); return 0;
}
static void m_freeifaddrs(struct m_if *a) { while (a) { struct m_if *n = a->next; free(a->name); free(a->addr); free(a->mask); free(a); a = n; } }

#define F(n, f) { n, (void *)(f) }
const struct nome funzioni_rete[] = {
    F("socket", m_socket), F("socketpair", m_socketpair), F("bind", m_bind), F("connect", m_connect), F("accept", m_accept), F("getsockname", m_getsockname), F("getpeername", m_getpeername),
    F("send", m_send), F("recv", m_recv), F("sendto", m_sendto), F("recvfrom", m_recvfrom), F("sendmsg", m_sendmsg), F("recvmsg", m_recvmsg), F("setsockopt", m_setsockopt), F("getsockopt", m_getsockopt), F("sendfile", m_sendfile),
    F("getaddrinfo", m_getaddrinfo), F("freeaddrinfo", m_freeaddrinfo), F("gai_strerror", m_gai), F("getnameinfo", m_getnameinfo), F("inet_pton", m_pton), F("inet_ntop", m_ntop), F("getifaddrs", m_getifaddrs), F("freeifaddrs", m_freeifaddrs),
    { 0, 0 }
};
