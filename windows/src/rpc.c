// RPC senza le intestazioni di Windows (che dichiarano queste funzioni con altri tipi).
#define NULL ((void *)0)
void *__stdcall GetProcessHeap(void); void *__stdcall HeapAlloc(void *, unsigned, __SIZE_TYPE__); int __stdcall HeapFree(void *, unsigned, void *); void __stdcall RaiseException(unsigned, unsigned, unsigned, const void *);
static int lw(const unsigned short *s) { int n = 0; while (s[n]) n++; return n; } static int la(const char *s) { int n = 0; while (s[n]) n++; return n; }
static void cw(unsigned short *d, const unsigned short *s) { d += lw(d); while ((*d++ = *s++)); } static void ca(char *d, const char *s) { d += la(d); while ((*d++ = *s++)); }
// RPC: nessun servizio dall'altra parte. I legami si creano (come su Windows, dove il collegamento avviene alla prima chiamata)
// e la chiamata fallisce con "servizio non disponibile" (nvdaControllerClient caricato da Java, stampa, ...).
long __stdcall RpcStringBindingComposeW(unsigned short *uuid, unsigned short *prot, unsigned short *addr, unsigned short *ep, unsigned short *opt, unsigned short **out) {
    if (!out) return 0; int n = 8; unsigned short *p[5] = { uuid, prot, addr, ep, opt }; for (int i = 0; i < 5; i++) if (p[i]) n += lw(p[i]) + 3;
    unsigned short *s = HeapAlloc(GetProcessHeap(), 8, n * 2); if (!s) return 14; if (uuid) { cw(s, uuid); cw(s, (unsigned short[]){ '@', 0 }); } if (prot) { cw(s, prot); cw(s, (unsigned short[]){ ':', 0 }); } if (addr) cw(s, addr);
    if (ep || opt) { cw(s, (unsigned short[]){ '[', 0 }); if (ep) cw(s, ep); if (opt) { cw(s, (unsigned short[]){ ',', 0 }); cw(s, opt); } cw(s, (unsigned short[]){ ']', 0 }); } *out = s; return 0; }
long __stdcall RpcStringBindingComposeA(char *uuid, char *prot, char *addr, char *ep, char *opt, char **out) {
    if (!out) return 0; int n = 8; char *p[5] = { uuid, prot, addr, ep, opt }; for (int i = 0; i < 5; i++) if (p[i]) n += la(p[i]) + 3;
    char *s = HeapAlloc(GetProcessHeap(), 8, n); if (!s) return 14; if (uuid) { ca(s, uuid); ca(s, "@"); } if (prot) { ca(s, prot); ca(s, ":"); } if (addr) ca(s, addr);
    if (ep || opt) { ca(s, "["); if (ep) ca(s, ep); if (opt) { ca(s, ","); ca(s, opt); } ca(s, "]"); } *out = s; return 0; }
long __stdcall RpcBindingFromStringBindingW(unsigned short *s, void **h) { if (!h) return 87; *h = HeapAlloc(GetProcessHeap(), 8, 16); return *h ? 0 : 14; }
long __stdcall RpcBindingFromStringBindingA(char *s, void **h) { return RpcBindingFromStringBindingW(0, h); }
long __stdcall RpcBindingFree(void **h) { if (h && *h) { HeapFree(GetProcessHeap(), 0, *h); *h = 0; } return 0; }
long __stdcall RpcBindingSetAuthInfoExW(void *h, unsigned short *n, unsigned l, unsigned a, void *i, unsigned z, void *q) { return 0; }
long __stdcall RpcBindingSetAuthInfoW(void *h, unsigned short *n, unsigned l, unsigned a, void *i, unsigned z) { return 0; }
long __stdcall RpcEpResolveBinding(void *h, void *i) { return 1722; }
long __stdcall RpcMgmtIsServerListening(void *h) { return 1722; }
__SIZE_TYPE__ NdrClientCall2(void *d, void *f, ...) { RaiseException(1722, 0, 0, 0); return 0; }
__SIZE_TYPE__ NdrClientCall3(void *p, unsigned n, void *r, ...) { RaiseException(1722, 0, 0, 0); return 0; }
__SIZE_TYPE__ NdrAsyncClientCall(void *d, void *f, ...) { RaiseException(1722, 0, 0, 0); return 0; }
