// Caricatore PE: sezioni, rilocazioni, importazioni, TLS, risorse.
#include "osu.h"
#include "riserva.h"
int osu_lin(void);

Mod *g_mods; u8 *g_exe, *g_self;
static Lock ml; static int n_tls = 1; /* il posto 0 e' sempre del programma: il suo codice lo da' per scontato */ static struct { u8 *start; u32 len, zero; DWORD *idx; Mod *m; } tlsd[512];
static int g_missing; static WCHAR *dll_dir;

// Librerie di sistema che questo file realizza da solo.
static const char *const builtin = " kbdit kbdus kbdfr kbdpo kbdsp d2d1 dwrite d3d9 fontsub wer kernel32 kernelbase ntdll user32 gdi32 gdi32full advapi32 sechost shell32 shlwapi shcore comctl32 comdlg32 msvcrt ucrtbase crtdll msvcrt20 msvcrt40 ole32 oleaut32 combase rpcrt4 ws2_32 wsock32 mswsock winmm version psapi imm32 uxtheme dwmapi msimg32 setupapi userenv bcrypt crypt32 cryptbase iphlpapi wtsapi32 powrprof winspool.drv secur32 dbghelp imagehlp netapi32 mpr normaliz bcryptprimitives usp10 oledlg propsys hid cfgmgr32 ncrypt cryptprimitives vcruntime140 vcruntime140_1 msvcr100 msvcr110 msvcr120 msvcr90 msvcr80 msvcr71 msvcr70 wintrust sensapi wininet msimg32 netapi32 wtsapi32 gdiplus msacm32 msvfw32 avifil32 opengl32 glu32 hhctrl.ocx winhttp oleacc urlmon shfolder msi windowscodecs httpapi mfplat mfplay mfreadwrite wldap32 activeds ";
static int in_elenco(const WCHAR *n, const char *elenco) {
    char b[80]; int i = 0; b[i++] = ' ';
    for (; n[i - 1] && i < 70; i++) b[i] = (char)lowW(n[i - 1]);
    b[i] = 0;
    if (!strncmp(b, " api-ms-win-", 12) || !strncmp(b, " ext-ms-win-", 12)) return 1;
    if (i > 5 && !strcmp(b + i - 4, ".dll")) i -= 4;
    b[i++] = ' '; b[i] = 0;
    return strstr(elenco, b) != 0;
}
static int is_builtin(const WCHAR *n) { return in_elenco(n, builtin); }
IMAGE_NT_HEADERS *nth(void *b) { return (IMAGE_NT_HEADERS *)((u8 *)b + ((IMAGE_DOS_HEADER *)b)->e_lfanew); }
Mod *mod_of(void *a) { for (Mod *m = g_mods; m; m = m->next) if (!m->builtin && (u8 *)a >= m->base && (u8 *)a < m->base + m->size) return m; return 0; }
static Mod *by_base(HMODULE h) { if (!h) h = (HMODULE)g_exe; for (Mod *m = g_mods; m; m = m->next) if (m->base == (u8 *)h) return m; return 0; }

// ---------------- esportazioni ----------------
static const struct { const char *dll; u16 ord; const char *name; } ords[] = {
    { "ws2_32", 1, "accept" }, { "ws2_32", 2, "bind" }, { "ws2_32", 3, "closesocket" }, { "ws2_32", 4, "connect" }, { "ws2_32", 5, "getpeername" }, { "ws2_32", 6, "getsockname" }, { "ws2_32", 7, "getsockopt" }, { "ws2_32", 8, "htonl" }, { "ws2_32", 9, "htons" }, { "ws2_32", 10, "ioctlsocket" }, { "ws2_32", 11, "inet_addr" }, { "ws2_32", 12, "inet_ntoa" }, { "ws2_32", 13, "listen" }, { "ws2_32", 14, "ntohl" }, { "ws2_32", 15, "ntohs" }, { "ws2_32", 16, "recv" }, { "ws2_32", 17, "recvfrom" }, { "ws2_32", 18, "select" }, { "ws2_32", 19, "send" }, { "ws2_32", 20, "sendto" }, { "ws2_32", 21, "setsockopt" }, { "ws2_32", 22, "shutdown" }, { "ws2_32", 23, "socket" }, { "ws2_32", 51, "gethostbyaddr" }, { "ws2_32", 52, "gethostbyname" }, { "ws2_32", 53, "getprotobyname" }, { "ws2_32", 55, "getservbyname" }, { "ws2_32", 56, "getservbyport" }, { "ws2_32", 57, "gethostname" }, { "ws2_32", 101, "WSAAsyncSelect" }, { "ws2_32", 111, "WSAGetLastError" }, { "ws2_32", 112, "WSASetLastError" }, { "ws2_32", 115, "WSAStartup" }, { "ws2_32", 116, "WSACleanup" }, { "ws2_32", 151, "__WSAFDIsSet" },
    { "shlwapi", 437, "IsOS" }, { "comctl32", 17, "InitCommonControls" }, { "comctl32", 410, "SetWindowSubclass" }, { "comctl32", 411, "GetWindowSubclass" }, { "comctl32", 412, "RemoveWindowSubclass" }, { "comctl32", 413, "DefSubclassProc" }, { "comctl32", 6, "CreateStatusWindowA" }, { "comctl32", 380, "LoadIconMetric" },
    { "oleaut32", 2, "SysAllocString" }, { "oleaut32", 3, "SysReAllocString" }, { "oleaut32", 4, "SysAllocStringLen" }, { "oleaut32", 6, "SysFreeString" }, { "oleaut32", 7, "SysStringLen" }, { "oleaut32", 8, "VariantInit" }, { "oleaut32", 9, "VariantClear" }, { "oleaut32", 10, "VariantCopy" }, { "oleaut32", 15, "SafeArrayCreate" }, { "oleaut32", 16, "SafeArrayDestroy" }, { "oleaut32", 17, "SafeArrayGetDim" }, { "oleaut32", 18, "SafeArrayGetElemsize" }, { "oleaut32", 19, "SafeArrayGetUBound" }, { "oleaut32", 20, "SafeArrayGetLBound" }, { "oleaut32", 21, "SafeArrayLock" }, { "oleaut32", 22, "SafeArrayUnlock" }, { "oleaut32", 23, "SafeArrayAccessData" }, { "oleaut32", 24, "SafeArrayUnaccessData" }, { "oleaut32", 411, "SafeArrayCreateVector" }, { "oleaut32", 149, "SysStringByteLen" }, { "oleaut32", 150, "SysAllocStringByteLen" },
    { "shell32", 680, "IsUserAnAdmin" }, { "uxtheme", 47, "DrawThemeBackgroundEx" }, { "uxtheme", 49, "OpenNcThemeData" }, { "uxtheme", 104, "RefreshImmersiveColorPolicyState" }, { "uxtheme", 106, "GetIsImmersiveColorUsingHighContrast" }, { "uxtheme", 132, "ShouldAppsUseDarkMode" }, { "uxtheme", 133, "AllowDarkModeForWindow" }, { "uxtheme", 135, "SetPreferredAppMode" }, { "uxtheme", 136, "FlushMenuThemes" }, { "uxtheme", 137, "IsDarkModeAllowedForWindow" }, { "uxtheme", 138, "ShouldSystemUseDarkMode" }, { "shell32", 155, "ILFree" }, { "shell32", 16, "ILFindLastID" }, { "shell32", 17, "ILRemoveLastID" }, { "shell32", 18, "ILClone" }, { "shell32", 19, "ILCloneFirst" }, { "shell32", 21, "ILIsEqual" }, { "shell32", 23, "ILIsParent" }, { "shell32", 24, "ILFindChild" }, { "shell32", 25, "ILCombine" }, { "shell32", 28, "SHILCreateFromPath" }, { "shell32", 152, "ILGetSize" }, { "shell32", 153, "ILGetNext" }, { "shell32", 154, "ILAppendID" }, { "shell32", 157, "ILCreateFromPathW" }, { "shell32", 189, "ILCreateFromPathA" }, { "shell32", 727, "SHGetImageList" }, { "shell32", 165, "SHCreateDirectory" }, { "comctl32", 381, "LoadIconWithScaleDown" },
    { "oleaut32", 5, "SysReAllocStringLen" }, { "oleaut32", 11, "VariantCopyInd" }, { "oleaut32", 12, "VariantChangeType" }, { "oleaut32", 25, "SafeArrayGetElement" }, { "oleaut32", 26, "SafeArrayPutElement" }, { "oleaut32", 35, "GetActiveObject" }, { "oleaut32", 40, "SafeArrayRedim" }, { "oleaut32", 114, "VarBstrFromDate" }, { "oleaut32", 147, "VariantChangeTypeEx" }, { "oleaut32", 148, "SafeArrayPtrOfIndex" }, { "oleaut32", 161, "LoadTypeLib" }, { "oleaut32", 162, "LoadRegTypeLib" }, { "oleaut32", 163, "RegisterTypeLib" }, { "oleaut32", 183, "LoadTypeLibEx" }, { "oleaut32", 184, "SystemTimeToVariantTime" }, { "oleaut32", 185, "VariantTimeToSystemTime" }, { "oleaut32", 186, "UnRegisterTypeLib" }, { "oleaut32", 200, "GetErrorInfo" }, { "oleaut32", 201, "SetErrorInfo" }, { "oleaut32", 202, "CreateErrorInfo" }, { "oleaut32", 277, "VarUI4FromStr" }, { "oleaut32", 417, "OleCreatePropertyFrame" }, { "oleaut32", 418, "OleLoadPicture" }, { "oleaut32", 419, "OleCreatePictureIndirect" }, { "oleaut32", 420, "OleCreateFontIndirect" }, { "oleaut32", 421, "OleTranslateColor" }, { "comctl32", 16, "CreateUpDownControl" }, { "oledlg", 8, "OleUIBusyA" }, { "winspool", 203, "GetDefaultPrinterW" }, { "ws2_32", 103, "WSAAsyncGetHostByName" }, { "ws2_32", 108, "WSACancelAsyncRequest" }, { "msi", 70, "MsiGetProductInfoW" }, { "msi", 204, "MsiEnumRelatedProductsA" }, { "msi", 205, "MsiEnumRelatedProductsW" }, { "shell32", 190, "ILCreateFromPathW" }, { "shell32", 2, "SHChangeNotifyRegister" }, { "shell32", 4, "SHChangeNotifyDeregister" }, { "shell32", 644, "SHChangeNotification_Lock" }, { "shell32", 645, "SHChangeNotification_Unlock" }, { "shell32", 701, "osu_nulla4" }, { "shlwapi", 2, "ParseURLW" }, { "shlwapi", 12, "SHCreateMemStream" },
    { "d2d1", 1, "D2D1CreateFactory" }, { "d2d1", 2, "D2D1MakeRotateMatrix" }, { "oleaut32", 27, "SafeArrayCopy" }, { "oleaut32", 30, "DispInvoke" }, { "oleaut32", 36, "SafeArrayAllocDescriptor" }, { "oleaut32", 37, "SafeArrayAllocData" }, { "oleaut32", 38, "SafeArrayDestroyDescriptor" }, { "oleaut32", 39, "SafeArrayDestroyData" }, { "oleaut32", 46, "VarParseNumFromStr" }, { "oleaut32", 94, "VarDateFromStr" }, { "oleaut32", 104, "VarCyFromStr" }, { "oleaut32", 113, "VarBstrFromCy" }, { "oleaut32", 146, "DispCallFunc" }, { "oleaut32", 177, "VarDecAdd" }, { "oleaut32", 178, "VarDecDiv" }, { "oleaut32", 179, "VarDecMul" }, { "oleaut32", 181, "VarDecSub" }, { "oleaut32", 189, "VarDecNeg" }, { "oleaut32", 190, "VarDecFromUI1" }, { "oleaut32", 191, "VarDecFromI2" }, { "oleaut32", 192, "VarDecFromI4" }, { "oleaut32", 193, "VarDecFromR4" }, { "oleaut32", 194, "VarDecFromR8" }, { "oleaut32", 197, "VarDecFromStr" }, { "oleaut32", 204, "VarDecCmp" }, { "oleaut32", 208, "VarI2FromDec" }, { "oleaut32", 212, "VarI4FromDec" }, { "oleaut32", 216, "VarR4FromDec" }, { "oleaut32", 220, "VarR8FromDec" }, { "oleaut32", 232, "VarBstrFromDec" }, { "oleaut32", 242, "VarDecFromUI2" }, { "oleaut32", 243, "VarDecFromUI4" }, { "oleaut32", 269, "VarUI2FromDec" }, { "oleaut32", 282, "VarUI4FromDec" }, { "oleaut32", 314, "VarBstrCmp" }, { "oleaut32", 240, "VarUI1FromDec" }, { "oleaut32", 345, "VarI8FromDec" }, { "oleaut32", 374, "VarDecFromI8" }, { "oleaut32", 375, "VarDecFromUI8" }, { "oleaut32", 441, "VarUI8FromDec" }, { "oleaut32", 412, "SafeArrayCopyData" }, { "shell32", 51, "PathResolve" }, { "shlwapi", 219, "QISearch" }, { "winspool", 203, "GetDefaultPrinterW" }, { "activeds", 3, "ADsGetObject" }, { "ws2_32", 54, "getprotobynumber" }, { "wsock32", 3, "closesocket" }, { "wsock32", 4, "connect" }, { "wsock32", 7, "getsockopt" }, { "wsock32", 8, "htonl" }, { "wsock32", 9, "htons" }, { "wsock32", 10, "inet_addr" }, { "wsock32", 11, "inet_ntoa" }, { "wsock32", 12, "ioctlsocket" }, { "wsock32", 15, "ntohs" }, { "wsock32", 16, "recv" }, { "wsock32", 18, "select" }, { "wsock32", 19, "send" }, { "wsock32", 23, "socket" }, { "wsock32", 51, "gethostbyaddr" }, { "wsock32", 52, "gethostbyname" }, { "wsock32", 55, "getservbyname" }, { "wsock32", 56, "getservbyport" }, { "wsock32", 111, "WSAGetLastError" }, { "wsock32", 112, "WSASetLastError" }, { "wsock32", 115, "WSAStartup" }, { "wsock32", 116, "WSACleanup" }, { "wsock32", 151, "__WSAFDIsSet" },
};
static const char *ordname(const char *dll, int ord) {
    int n = 0; while (dll[n] && dll[n] != '.') n++;
    for (int i = 0; i < LEN(ords); i++) if (ords[i].ord == ord && ((int)strlen(ords[i].dll) == n && !_strnicmp(ords[i].dll, dll, n))) return ords[i].name;
    if (!_strnicmp(dll, "wsock32", 7)) return ordname("ws2_32", ord);
    if (!_strnicmp(dll, "wldap32", 7)) return "ldap_vuota";
    return 0;
}
static Mod *load(const WCHAR *n, const WCHAR *dir, int must); static int in_ritardo(const char *dll, const char *fun);
static void *resolve(Mod *m, const char *dll, const char *name, int ord); static void *di_riserva(const char *n);
static void *exp_find(Mod *m, const char *name, int ord, int depth) {
    if (depth > 8) return 0;
    u8 *b = m->base; IMAGE_DATA_DIRECTORY d = nth(b)->OptionalHeader.DataDirectory[0];
    if (!d.VirtualAddress) return 0;
    IMAGE_EXPORT_DIRECTORY *e = (void *)(b + d.VirtualAddress);
    u32 *fn = (u32 *)(b + e->AddressOfFunctions), *nm = (u32 *)(b + e->AddressOfNames); u16 *od = (u16 *)(b + e->AddressOfNameOrdinals); u32 i;
    if (name) {
        int lo = 0, hi = (int)e->NumberOfNames - 1; i = ~0u;
        while (lo <= hi) { int k = (lo + hi) / 2, c = strcmp(name, (char *)b + nm[k]); if (!c) { i = od[k]; break; } if (c < 0) hi = k - 1; else lo = k + 1; }
        if (i == ~0u) return 0;
    } else i = ord - e->Base;
    if (i >= e->NumberOfFunctions || !fn[i]) return 0;
    if (fn[i] >= d.VirtualAddress && fn[i] < d.VirtualAddress + d.Size) { // rimando a un'altra libreria
        char t[256]; char *f = (char *)b + fn[i]; int k = 0; while (f[k] && k < 250) { t[k] = f[k]; k++; } t[k] = 0;
        char *dot = strrchr(t, '.'); if (!dot) return 0; *dot = 0;
        WCHAR *w = A2W(t); Mod *o = load(w, 0, 1); xfree(w); if (!o) return 0;
        if (o->builtin && dot[1] != '#') { void *p = resolve(o, t, dot + 1, 0); return p ? p : di_riserva(dot + 1); } return dot[1] == '#' ? exp_find(o, 0, atoi(dot + 2), depth + 1) : exp_find(o, dot + 1, 0, depth + 1);
    }
    return b + fn[i];
}
int atoi(const char *);
static int WINAPI not_there(void) { LOG("[osu] chiamata a una funzione di Windows non ancora disponibile"); SetLastError(ERROR_CALL_NOT_IMPLEMENTED); return 0; }

// Le funzioni che non realizziamo: chi le nomina parte lo stesso, chi le chiama riceve l'errore di un servizio assente.
typedef struct { const char *n; int tipo, detto; } Ris; typedef struct { Ris r; u8 c[48]; } RisB;
static ULONG_PTR ris_chiama(Ris *r) {
    static const int e[] = { 0, E_NOTIMPL, ERROR_CALL_NOT_IMPLEMENTED, (int)0xC0000002, -1 };
    if (!InterlockedExchange((volatile LONG *)&r->detto, 1)) LOG("[osu] %s: non ancora disponibile", r->n);
    SetLastError(ERROR_CALL_NOT_IMPLEMENTED); return (ULONG_PTR)(LONG_PTR)e[r->tipo];
}
static void *ris_fa(const char *n, int parole, int tipo) {
    static Lock l; static RisB *z; static int left;
    lock(&l); if (!left) { i64 r = sc(S_MMAP, 0, 1 << 16, 7, RVA64 ? 0x22 : 0x62, ~0ull, 0); if (r < 0 && r > -4096) { unlock(&l); return 0; } z = (void *)(uintptr_t)r; left = (1 << 16) / sizeof *z; }
    Ris *r = &z->r; u8 *q = z->c, *c = q; z++; left--; unlock(&l); r->n = n; r->tipo = tipo; ULONG_PTR v;
#define M(...) do { static const u8 c_[] = { __VA_ARGS__ }; memcpy(q, c_, sizeof c_); q += sizeof c_; } while (0)
#define PTR(x) do { v = (ULONG_PTR)(x); memcpy(q, &v, sizeof v); q += sizeof v; } while (0)
    if (ARM) { M(0x60,0,0,0x58, 0x89,0,0,0x58, 0x20,1,0x1F,0xD6); while (((ULONG_PTR)q ^ (ULONG_PTR)c) & 7) q += 4; PTR(r); PTR(ris_chiama); u32 *k = (u32 *)c; int v0 = (int)(q - c) - 16; k[0] = 0x58000000 | (v0 / 4) << 5; k[1] = 0x58000009 | ((v0 + 4) / 4) << 5; } // ldr x0,r; ldr x9,ris_chiama; br x9
    else if (RVA64) { M(0x48, 0xB9); PTR(r); M(0x48, 0xB8); PTR(ris_chiama); M(0xFF, 0xE0); }
    else { M(0x68); PTR(r); M(0xB8); PTR(ris_chiama); M(0xFF, 0xD0, 0x59, 0xC2); u16 k = (u16)(parole * 4); memcpy(q, &k, 2); }
#undef M
#undef PTR
    return c;
}
static void *riserva(const char *n) {
    static struct { const char *n; void *p; } fatte[1024]; static int nf; int l = strlen(n);
    for (int i = 0; i < nf; i++) if (!strcmp(fatte[i].n, n)) return fatte[i].p;
    for (const char *p = riserva_fun; *p; p += strlen(p) + 1) if (!strncmp(p, n, l) && strlen(p) == (size_t)l + 2) {
        void *f = ris_fa(n, p[l] - '0', p[l + 1] - '0'); if (f && nf < LEN(fatte)) { char *c = xmalloc(l + 1); strcpy(c, n); fatte[nf].n = c; fatte[nf++].p = f; ((RisB *)((u8 *)f - sizeof(Ris)))->r.n = c; } return f;
    }
    return 0;
}
// A 64 bit gli argomenti non vanno tolti dalla pila: si puo' rispondere anche per un nome mai visto.
static void *di_riserva(const char *n) { void *p = n ? riserva(n) : 0; if (p || !RVA64 || (n && n[0] == '?')) return p; char *c = 0; if (n) { c = xmalloc(strlen(n) + 1); strcpy(c, n); } return ris_fa(c ? c : "#", 0, 0); }
static void *resolve(Mod *m, const char *dll, const char *name, int ord) {
    if (m->builtin && !name) { name = ordname(dll, ord); if (!name) return 0; }
    void *p = exp_find(m, name, ord, 0);
    if (!p && m->builtin && name) { // nomi del C++ e funzioni che da noi si chiamano k_...
        static const char *const al[][2] = { { "??2@YAPEAX_K@Z", "malloc" }, { "??2@YAPAXI@Z", "malloc" }, { "??_U@YAPEAX_K@Z", "malloc" }, { "??_U@YAPAXI@Z", "malloc" }, { "??3@YAXPEAX@Z", "free" }, { "??3@YAXPAX@Z", "free" }, { "??_V@YAXPEAX@Z", "free" }, { "??_V@YAXPAX@Z", "free" }, { "?terminate@@YAXXZ", "terminate" }, { "_o_malloc", "malloc" }, { "log2l", "log2" }, { "__stdio_common_vsprintf_p", "__stdio_common_vsprintf" }, { "__stdio_common_vswprintf_p", "__stdio_common_vswprintf" }, { "RtlGetLastWin32Error", "GetLastError" }, { "RtlEnterCriticalSection", "EnterCriticalSection" }, { "RtlLeaveCriticalSection", "LeaveCriticalSection" }, { "RtlInitializeCriticalSection", "InitializeCriticalSection" }, { "RtlDeleteCriticalSection", "DeleteCriticalSection" } };
        for (int i = 0; i < LEN(al); i++) if (!strcmp(al[i][0], name)) return exp_find(m, al[i][1], 0, 0);
        extern void *cx_find(const char *); if (name[0] == '?' && (p = cx_find(name))) return p;
        char t[200]; if (strlen(name) < 190) { t[0] = 'k'; t[1] = '_'; strcpy(t + 2, name); p = exp_find(m, t, 0, 0); }
    }
    return p;
}
#ifdef TRACCIA // solo per le prove: scrive ogni funzione chiamata e da dove
static void trace_log(const char *n, void *from, ULONG_PTR *a) { if (!strcmp(n, "FindFirstFileW") || !strcmp(n, "GetFileAttributesW")) LOG("%s '%S'", n, (WCHAR *)a[0]); int z = strlen(n); if (n[0] == 'R' && n[1] == 'e' && n[2] == 'g' && n[3] != 'i' && !ISRES(a[1])) { if (n[z - 1] == 'W') LOG("%s '%S'", n, (WCHAR *)a[1]); else if (n[z - 1] == 'A') LOG("%s '%s'", n, (char *)a[1]); return; } LOG("%s(%llx,%llx,%llx,%llx) da %p", n, (u64)a[0], (u64)a[1], (u64)a[2], (u64)a[3], from); if (n[0] == 'l' && n[1] == 's' && !ISRES(a[1])) LOG("  '%S'", (WCHAR *)a[n[4] == 'l' ? 0 : 1]); if (a[0] == 0xEEDFADE && n[0] == 'R') { ULONG_PTR *v = (void *)a[3], *o = (void *)v[1]; char *m = W2A((WCHAR *)o[1]); LOG("  Delphi: %s", m); } }
static void *traced(const char *n, void *p) {
    static const char *const no[] = { "EnterCriticalSection", "LeaveCriticalSection", "TlsGetValue", "FlsGetValue", "GetLastError", "SetLastError", "HeapAlloc", "HeapFree", "HeapSize", "MultiByteToWideChar", "WideCharToMultiByte", "EncodePointer", "DecodePointer", "InterlockedDecrement", "InterlockedIncrement", "_acmdln", "_wcmdln", "_iob", "__initenv", "_ctype",
        "strcmp", "free", "calloc", "memmove", "malloc", "memcpy", "memcmp", "isalnum", "GetCurrentThreadId", "towlower", "GetRgnBox", "pow", "memset", "strlen", "GetObjectType", "DeleteObject", "CreateRectRgn", "__RTDynamicCast", "CombineRgn", "CompareStringW", "_unlock_locales", "_lock_locales", "GetDesktopWindow", "PeekMessageW", "GetExitCodeProcess", "wcslen", "___lc_locale_name_func", "toupper", "tolower", "___lc_codepage_func", "GetTickCount64", "memchr", "___mb_cur_max_func", "_msize", "isdigit", "OffsetRgn", "GetPropW", "ReleaseSRWLockExclusive", "AcquireSRWLockExclusive", "TryAcquireSRWLockExclusive" }; if (!n || n[0] == '_' && RVA64 == 0 && 0) return p; for (int i = 0; i < LEN(no); i++) if (!strcmp(n, no[i])) return p;
    if ((u8 *)p < g_self || !uenv("TRACCIA")) return p; extern char dati_[] asm("__data_start__"); if ((char *)p >= dati_) return p;
    static u8 *z; static int left; if (left < 192) { z = (u8 *)(uintptr_t)sc(S_MMAP, 0, 1 << 20, 7, RVA64 ? 0x22 : 0x62, ~0ull, 0); left = 1 << 20; } u8 *s = z, *q = z; z += 192; left -= 192;
#define B(...) do { static const u8 c_[] = { __VA_ARGS__ }; memcpy(q, c_, sizeof c_); q += sizeof c_; } while (0)
#define V(x) do { ULONG_PTR v_ = (ULONG_PTR)(x); memcpy(q, &v_, sizeof v_); q += sizeof v_; } while (0)
    if (RVA64) { // salva gli argomenti nello spazio del chiamante
        B(0x48,0x89,0x4C,0x24,8, 0x48,0x89,0x54,0x24,16, 0x4C,0x89,0x44,0x24,24, 0x4C,0x89,0x4C,0x24,32, 0x48,0x8B,0x14,0x24, 0x4C,0x8D,0x44,0x24,8, 0x48,0x83,0xEC,0x68, 0x0F,0x11,0x44,0x24,0x20, 0x0F,0x11,0x4C,0x24,0x30, 0x0F,0x11,0x54,0x24,0x40, 0x0F,0x11,0x5C,0x24,0x50, 0x48,0xB9); V(n); B(0x48,0xB8); V(trace_log);
        B(0xFF,0xD0, 0x0F,0x10,0x44,0x24,0x20, 0x0F,0x10,0x4C,0x24,0x30, 0x0F,0x10,0x54,0x24,0x40, 0x0F,0x10,0x5C,0x24,0x50, 0x48,0x83,0xC4,0x68, 0x48,0x8B,0x4C,0x24,8, 0x48,0x8B,0x54,0x24,16, 0x4C,0x8B,0x44,0x24,24, 0x4C,0x8B,0x4C,0x24,32, 0x48,0xB8); V(p); B(0xFF,0xE0);
    } else { B(0x60, 0x8D,0x44,0x24,36, 0x8B,0x54,0x24,32, 0x50,0x52,0x68); V(n); B(0xB8); V(trace_log); B(0xFF,0xD0, 0x83,0xC4,12, 0x61, 0x68); V(p); B(0xC3); }
    return s;
}
#endif
static int bind(Mod *m, const WCHAR *dir) {
    u8 *b = m->base; IMAGE_NT_HEADERS *h = nth(b); IMAGE_DATA_DIRECTORY d = h->OptionalHeader.DataDirectory[1];
    if (d.VirtualAddress) for (IMAGE_IMPORT_DESCRIPTOR *i = (void *)(b + d.VirtualAddress); i->Name; i++) {
        char *dn = (char *)b + i->Name; WCHAR *w = A2W(dn); Mod *o = load(w, dir, 1); xfree(w);
        IMAGE_THUNK_DATA *t = (void *)(b + (i->OriginalFirstThunk ? i->OriginalFirstThunk : i->FirstThunk)), *a = (void *)(b + i->FirstThunk);
        for (; t->u1.AddressOfData; t++, a++) {
            int isord = IMAGE_SNAP_BY_ORDINAL(t->u1.Ordinal); const char *nm = isord ? 0 : (char *)((IMAGE_IMPORT_BY_NAME *)(b + t->u1.AddressOfData))->Name;
            void *p = o ? resolve(o, dn, nm, isord ? (int)IMAGE_ORDINAL(t->u1.Ordinal) : 0) : 0;
            if (!p && o && o->builtin && (p = di_riserva(nm))) LOG("di riserva %s!%s", dn, nm ? nm : "#");
            if (!p) {
                g_missing++;
                if (nm) LOG("manca %s!%s", dn, nm); else LOG("manca %s!#%d", dn, (int)IMAGE_ORDINAL(t->u1.Ordinal));
                p = (void *)not_there;
            }
#ifdef TRACCIA
            if (o && o->builtin) p = traced(nm ? nm : ordname(dn, (int)IMAGE_ORDINAL(t->u1.Ordinal)), p);
#endif
            a->u1.Function = (ULONG_PTR)p;
        }
    }
    return 0; // le importazioni ritardate le chiede il programma stesso, quando servono: vedi in_ritardo
}
// Un programma nomina fra le importazioni ritardate questa libreria, o questa funzione? Se manca non puo' farne a meno: si ferma.
static int in_ritardo(const char *dll, const char *fun) {
    for (Mod *m = g_mods; m; m = m->next) {
        if (m->builtin) continue; IMAGE_DATA_DIRECTORY d = nth(m->base)->OptionalHeader.DataDirectory[13]; if (!d.VirtualAddress || d.VirtualAddress >= m->size) continue;
        struct Rit { DWORD attr, nome, mod, iat, nomi, bound, unload, tempo; } *r = (void *)(m->base + d.VirtualAddress);
        for (; r->nome; r++) {
            if (!(r->attr & 1)) break; // il vecchio formato, con indirizzi veri
            if (dll) { if (!_stricmp((char *)m->base + r->nome, dll)) return 1; continue; }
            for (IMAGE_THUNK_DATA *t = (void *)(m->base + r->nomi); t->u1.AddressOfData; t++) if (!IMAGE_SNAP_BY_ORDINAL(t->u1.Ordinal) && !strcmp((char *)((IMAGE_IMPORT_BY_NAME *)(m->base + t->u1.AddressOfData))->Name, fun)) return 1;
        }
    }
    return 0;
}

static Mod *map_image(const char *up, const WCHAR *wp, int exe) { // exe: 1 il programma, 2 solo dati
    i64 fd = sys3(S_OPEN, P(up), 0x80000, 0); if (fd < 0) { SetLastError(kerr(fd)); return 0; }
    u8 hd[4096]; memset(hd, 0, sizeof hd); sys4(S_PREAD, fd, P(hd), sizeof hd, 0);
    IMAGE_DOS_HEADER *dz = (void *)hd; IMAGE_NT_HEADERS *h = 0;
    if (dz->e_magic == 0x5A4D && dz->e_lfanew < 3000) h = (void *)(hd + dz->e_lfanew);
    if (!h || h->Signature != 0x4550 || (h->OptionalHeader.Magic != 0x20B && h->OptionalHeader.Magic != 0x10B)) h = 0;
    int altra = h && (h->OptionalHeader.Magic != (RVA64 ? 0x20B : 0x10B) || h->FileHeader.Machine != (ARM ? 0xAA64 : RVA64 ? 0x8664 : 0x14C)); // di un altro processore: si apre solo per leggerne le risorse
    if (!h || (altra && exe != 2)) { sys1(S_CLOSE, fd); SetLastError(ERROR_BAD_EXE_FORMAT); return 0; }
    u32 size = (h->OptionalHeader.SizeOfImage + 4095) & ~4095u; u8 *want = altra ? 0 : (u8 *)(ULONG_PTR)h->OptionalHeader.ImageBase;
    int reloc = !(h->FileHeader.Characteristics & IMAGE_FILE_RELOCS_STRIPPED);
    i64 r = altra ? -1 : sc(S_MMAP, P(want), size, 3, 0x100022, ~0ull, 0); // MAP_FIXED_NOREPLACE
    if (r < 0 && r > -4096) {
        if (exe == 1 && !reloc) { LOG("[osu] l'indirizzo %p richiesto dal programma e' occupato", want); sys1(S_CLOSE, fd); SetLastError(ERROR_BAD_EXE_FORMAT); return 0; }
        r = sc(S_MMAP, 0, size, 3, RVA64 ? 0x22 : 0x62, ~0ull, 0);
        if (r < 0 && r > -4096) { sys1(S_CLOSE, fd); SetLastError(ERROR_NOT_ENOUGH_MEMORY); return 0; }
    }
    u8 *b = (u8 *)(uintptr_t)r; u32 hs = h->OptionalHeader.SizeOfHeaders;
    sys4(S_PREAD, fd, P(b), hs < size ? hs : size, 0);
    IMAGE_NT_HEADERS *n = nth(b); IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(n);
    for (int i = 0; i < n->FileHeader.NumberOfSections; i++) {
        u32 raw = s[i].SizeOfRawData, vs = s[i].Misc.VirtualSize ? (s[i].Misc.VirtualSize + 4095) & ~4095u : raw;
        if (raw > vs) raw = vs;
        if (s[i].VirtualAddress >= size) continue;
        if (raw > size - s[i].VirtualAddress) raw = size - s[i].VirtualAddress;
        u32 o = 0; while (o < raw) { i64 k = sys4(S_PREAD, fd, P(b + s[i].VirtualAddress + o), raw - o, (u64)(s[i].PointerToRawData & ~511u) + o); if (k <= 0) break; o += (u32)k; }
    }
    sys1(S_CLOSE, fd);
    i64 delta = altra ? 0 : (i64)((u64)(uintptr_t)b - (u64)n->OptionalHeader.ImageBase);
    IMAGE_DATA_DIRECTORY rd = n->OptionalHeader.DataDirectory[5];
    if (delta && rd.VirtualAddress) for (u8 *p = b + rd.VirtualAddress, *e = p + rd.Size; p < e;) {
        IMAGE_BASE_RELOCATION *q = (void *)p; if (!q->SizeOfBlock) break;
        u16 *w = (u16 *)(q + 1); int c = (q->SizeOfBlock - 8) / 2;
        while (c--) { u8 *x = b + q->VirtualAddress + (*w & 0xFFF); int t = *w++ >> 12; if (t == 3) *(u32 *)x += (u32)delta; else if (t == 10) *(u64 *)x += delta; else if (t == 1) *(u16 *)x += (u16)(delta >> 16); else if (t == 2) *(u16 *)x += (u16)delta; }
        p += q->SizeOfBlock;
    }
    if (delta) n->OptionalHeader.ImageBase = (ULONG_PTR)b;
    Mod *m = xalloc(sizeof *m); m->base = b; m->size = size; m->path = wdup(wp); WCHAR *sl = wcsrchr(m->path, '\\'); m->name = sl ? sl + 1 : m->path; m->refs = 1; m->tls = -1; if (uenv("OSU_BASI")) LOG("BASE %x %x %S", (u32)(ULONG_PTR)b, size, m->name);
    Mod **q = &g_mods; while (*q) q = &(*q)->next; *q = m;
    return m;
}
static void protect(Mod *m) {
    IMAGE_NT_HEADERS *n = nth(m->base); IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(n);
    if (n->OptionalHeader.SectionAlignment < 4096) { sys3(S_MPROTECT, P(m->base), m->size, 7); return; }
    for (int i = 0; i < n->FileHeader.NumberOfSections; i++) {
        u32 c = s[i].Characteristics; int p = 1 | (c & IMAGE_SCN_MEM_WRITE ? 2 : 0) | (c & IMAGE_SCN_MEM_EXECUTE ? 4 : 0);
        u32 z = ((s[i].Misc.VirtualSize ? s[i].Misc.VirtualSize : s[i].SizeOfRawData) + 4095) & ~4095u;
        if (z) sys3(S_MPROTECT, P(m->base + s[i].VirtualAddress), z, p);
    }
}
static void tls_setup(Mod *m) {
    IMAGE_DATA_DIRECTORY d = nth(m->base)->OptionalHeader.DataDirectory[9]; if (!d.VirtualAddress) return;
    IMAGE_TLS_DIRECTORY *t = (void *)(m->base + d.VirtualAddress);
    int i = m->base == g_exe ? 0 : n_tls++; tlsd[i].start = (u8 *)(ULONG_PTR)t->StartAddressOfRawData; tlsd[i].len = (u32)(t->EndAddressOfRawData - t->StartAddressOfRawData); tlsd[i].zero = t->SizeOfZeroFill; tlsd[i].idx = (DWORD *)(ULONG_PTR)t->AddressOfIndex; tlsd[i].m = m;
    *tlsd[i].idx = i; m->tls = i;
}
// Una libreria caricata a programma avviato deve avere i suoi dati per thread anche nei thread gia' partiti.
static u8 *tebs[2048]; static int ntebs; static Lock tebl;
void teb_vivo(u8 *t, int vivo) { lock(&tebl); if (vivo) { if (ntebs < LEN(tebs)) tebs[ntebs++] = t; } else for (int i = 0; i < ntebs; i++) if (tebs[i] == t) { tebs[i] = tebs[--ntebs]; break; } unlock(&tebl); }
static void tls_in(u8 *t, int i) {
    void ***pp = (void ***)(t + (RVA64 ? 0x58 : 0x2C)); if (!*pp) *pp = xalloc(LEN(tlsd) * sizeof(void *));
    if (!(*pp)[i]) { u8 *b = xalloc(tlsd[i].len + tlsd[i].zero + 64); memcpy(b, tlsd[i].start, tlsd[i].len); (*pp)[i] = b; }
}
static void tls_block(int i) { lock(&tebl); tls_in(teb(), i); for (int k = 0; k < ntebs; k++) tls_in(tebs[k], i); unlock(&tebl); }
static void call_tls(Mod *m, int reason) {
    IMAGE_DATA_DIRECTORY d = nth(m->base)->OptionalHeader.DataDirectory[9]; if (!d.VirtualAddress) return;
    IMAGE_TLS_DIRECTORY *t = (void *)(m->base + d.VirtualAddress);
    PIMAGE_TLS_CALLBACK *c = (void *)(ULONG_PTR)t->AddressOfCallBacks;
    if (c) for (; *c; c++) (*c)(m->base, reason, 0);
}
typedef BOOL (WINAPI *DllMainF)(HINSTANCE, DWORD, LPVOID);
static BOOL call_main(Mod *m, int reason) {
    DWORD ep = nth(m->base)->OptionalHeader.AddressOfEntryPoint;
    call_tls(m, reason);
    if (!ep || m->base == g_exe || m->builtin) return TRUE;
    // Alla fine del programma l'ultimo parametro non e' zero: cosi' le librerie non smontano cio' che un'altra, ancora da fermare, puo' chiamare.
    return ((DllMainF)(m->base + ep))((HINSTANCE)m->base, reason, reason == DLL_PROCESS_DETACH ? (void *)1 : 0);
}
void tls_thread(int reason) {
    if (reason == DLL_THREAD_ATTACH) { lock(&tebl); for (int i = 0; i < n_tls; i++) tls_in(teb(), i); unlock(&tebl); }
    if (reason != DLL_PROCESS_DETACH) { for (Mod *m = g_mods; m; m = m->next) if (!m->builtin && m->inited == 1) call_main(m, reason); return; }
    for (;;) { Mod *u = 0; for (Mod *m = g_mods; m; m = m->next) if (!m->builtin && m->inited == 1 && m->refs > 0 && (!u || m->ordine > u->ordine)) u = m; if (!u) return; u->inited = 5; call_main(u, reason); } // chi e' partito per ultimo si ferma per primo
}
static int exists(const char *u) { KStat s; return sys2(S_STAT, P(u), P(&s)) >= 0 && (s.mode & 0xF000) == 0x8000; }
WCHAR *cat3(const WCHAR *a, const WCHAR *b, const WCHAR *c) { WCHAR *r = xmalloc((wcslen(a) + wcslen(b) + wcslen(c) + 1) * 2); wcscpy(r, a); wcscat(r, b); wcscat(r, c); return r; }
WCHAR *exe_dir(void) { WCHAR *d = wdup(g_mods->path); WCHAR *s = wcsrchr(d, '\\'); if (s) *s = 0; return d; }

typedef struct Cart { WCHAR *d; struct Cart *dopo; } Cart; static Cart *dll_altre; // cartelle di AddDllDirectory
static void prova(const WCHAR *dir, const WCHAR *leaf, WCHAR **found, char **u) { WCHAR *f = cat3(dir, L"\\", leaf); char *q = upath(f); if (q && exists(q)) { *found = fullpath(f); *u = q; } else xfree(q); xfree(f); }
void *WINAPI AddDllDirectory(PCWSTR d) { if (!d) { SetLastError(ERROR_INVALID_PARAMETER); return 0; } Cart *c = xalloc(sizeof *c); c->d = wdup(d); c->dopo = dll_altre; return dll_altre = c; }
BOOL WINAPI RemoveDllDirectory(void *v) { Cart *c = v; if (!c) return FALSE; c->d = 0; return TRUE; }
// Le librerie "affiancate" di Windows: C:\Windows\WinSxS\<processore>_<nome>_..., si prende la cartella piu' recente che ha il file.
static void sxs(const WCHAR *leaf, WCHAR **found, char **u) {
    WIN32_FIND_DATAW d; HANDLE h = FindFirstFileW(RVA64 ? L"C:\\Windows\\WinSxS\\amd64_*" : L"C:\\Windows\\WinSxS\\x86_*", &d); if (h == INVALID_HANDLE_VALUE) return;
    WCHAR meglio[260] = L"";
    do { if (!(d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) || wcslen(d.cFileName) > 200) continue; WCHAR *c = cat3(L"C:\\Windows\\WinSxS\\", d.cFileName, L""), *f = 0; char *q = 0; prova(c, leaf, &f, &q); xfree(c); if (f && _wcsicmp(d.cFileName, meglio) > 0) wcscpy(meglio, d.cFileName); xfree(f); xfree(q); } while (FindNextFileW(h, &d));
    FindClose(h); if (meglio[0]) { WCHAR *c = cat3(L"C:\\Windows\\WinSxS\\", meglio, L""); prova(c, leaf, found, u); xfree(c); }
}
static Mod *load(const WCHAR *nm, const WCHAR *dir, int must) {
    const WCHAR *base = nm; for (const WCHAR *p = nm; *p; p++) if (*p == '\\' || *p == '/') base = p + 1;
    WCHAR leaf[260]; int n = 0; while (base[n] && n < 250) { leaf[n] = base[n]; n++; } leaf[n] = 0;
    if (!wcschr(leaf, '.')) wcscat(leaf, L".dll"); else if (n && leaf[n - 1] == '.') leaf[n - 1] = 0;
    for (Mod *m = g_mods; m; m = m->next) if (!_wcsicmp(m->name, leaf) && (base == nm || !m->builtin || 1)) { m->refs++; return m; }
    WCHAR *found = 0; char *u = 0;
    if (base != nm) { found = fullpath(nm); if (!wcschr(base, '.')) { WCHAR *t = cat3(found, L".dll", L""); xfree(found); found = t; } u = upath(found); if (!u || !exists(u)) { xfree(u); xfree(found); found = 0; u = 0; } }
    // Le librerie di sistema sono sempre le nostre; le altre si cercano accanto al programma.
    int bi = is_builtin(leaf);
    // Visual C++ 2005 e 2008: se il pacchetto di Microsoft e' stato installato (Windows\WinSxS) si usa quello, che ha
    // anche tutta la parte C++ (MSVCP90 la vuole dalla sua MSVCR90). Deve stare proprio li': altrove si rifiuta (R6034).
    if (!found && bi && (!_wcsicmp(leaf, L"msvcr90.dll") || !_wcsicmp(leaf, L"msvcr80.dll"))) { sxs(leaf, &found, &u); if (found) bi = 0; }
    if (!found && !bi) {
        WCHAR *ed = exe_dir(); const WCHAR *ds[6] = { dir, ed, dll_dir, RVA64 ? L"C:\\Windows\\System32" : L"C:\\Windows\\SysWOW64", L"C:\\Windows\\System32", L"." };
        for (int i = 0; i < 6 && !found; i++) { if (!ds[i]) continue; WCHAR *f = cat3(ds[i], L"\\", leaf); u = upath(f); if (u && exists(u)) found = fullpath(f); else { xfree(u); u = 0; } xfree(f); }
        for (Cart *c = dll_altre; c && !found; c = c->dopo) if (c->d) prova(c->d, leaf, &found, &u);
        WCHAR *pt = xmalloc(65536); DWORD l = GetEnvironmentVariableW(L"PATH", pt, 32767); if (l && l < 32767) for (WCHAR *a = pt; a && !found;) { WCHAR *z = wcschr(a, ';'); if (z) *z++ = 0; if (*a) prova(a, leaf, &found, &u); a = z; } xfree(pt);
        if (!found) sxs(leaf, &found, &u);
        xfree(ed);
    }
    if (!found && !bi && in_elenco(leaf, riserva_dll)) { char *a = W2A(leaf); bi = must || in_ritardo(a, 0); xfree(a); }
    if (bi && !u) {
        Mod *m = xalloc(sizeof *m); m->base = g_self; m->size = nth(g_self)->OptionalHeader.SizeOfImage; m->builtin = 1; m->inited = 1; m->refs = 1; m->tls = -1;
        m->path = cat3(L"C:\\Windows\\System32\\", leaf, L""); m->name = wcsrchr(m->path, '\\') + 1;
        Mod **q = &g_mods; while (*q) q = &(*q)->next; *q = m; return m;
    }
    if (!found) { if (must) { g_missing++; LOG("manca la libreria %S", nm); } SetLastError(ERROR_MOD_NOT_FOUND); return 0; }
    Mod *m = map_image(u, found, 0); xfree(u);
    if (m) {
        WCHAR *d2 = wdup(found); WCHAR *s = wcsrchr(d2, '\\'); if (s) *s = 0;
        bind(m, d2); xfree(d2); protect(m); tls_setup(m);
    } else if (must) { g_missing++; LOG("la libreria %S non si carica", nm); }
    xfree(found); return m;
}
// Prima le librerie da cui il modulo dipende, poi lui: ogni DllMain parte una volta sola, anche se una carica altre librerie.
static int init_mod(Mod *m) {
    if (m->inited || m->builtin) return 1; m->inited = 3; u8 *b = m->base; IMAGE_DATA_DIRECTORY d = nth(b)->OptionalHeader.DataDirectory[1];
    if (d.VirtualAddress) for (IMAGE_IMPORT_DESCRIPTOR *i = (void *)(b + d.VirtualAddress); i->Name; i++) {
        WCHAR *w = A2W((char *)b + i->Name); for (Mod *o = g_mods; o; o = o->next) if (!_wcsicmp(o->name, w)) { if (!init_mod(o)) { xfree(w); return 0; } break; } xfree(w);
    }
    static int ordine; m->ordine = ++ordine; m->inited = 1; if (m->tls >= 0) tls_block(m->tls); if (call_main(m, DLL_PROCESS_ATTACH) || b == g_exe) return 1; LOG("[osu] %S non parte (DllMain)", m->name); m->inited = 4; return 0;
}
// Il blocco del caricatore resta preso durante DllMain, come in Windows, e chi lo tiene puo' riprenderlo.
static volatile DWORD ml_di; static int ml_n;
static void mlock(void) { DWORD t = GetCurrentThreadId(); if (ml_di == t) { ml_n++; return; } lock(&ml); ml_di = t; ml_n = 1; }
static void munlock_(void) { if (!--ml_n) { ml_di = 0; unlock(&ml); } }
extern IMAGE_DOS_HEADER __ImageBase;
int osu_load_exe(const char *up, int probe) {
    g_self = (u8 *)&__ImageBase; WCHAR *wp = wpath(up);
    Mod *m = map_image(up, wp, 1); if (!m) { LOG("[osu] %s: non e' un programma Windows che posso caricare", up); return 126; }
    g_exe = m->base; *(void **)(peb() + (RVA64 ? 0x10 : 8)) = g_exe;
    WCHAR *d = exe_dir(); bind(m, d); xfree(d);
    if (g_missing) LOG("[osu] mancano %d funzioni", g_missing);
    if (nth(g_exe)->OptionalHeader.DataDirectory[14].VirtualAddress) { LOG("[osu] programma .NET: serve un ambiente che non c'e' ancora"); return 126; }
    if (g_missing && !uenv("OSU_FORZA")) return 126;
    if (probe) return 100;
    protect(m); tls_setup(m); init_mod(m);
    return 0;
}

// ---------------- API dei moduli ----------------
static void ultima(const WCHAR *n) { const WCHAR *b = n; for (const WCHAR *p = n; *p; p++) if (*p == '\\' || *p == '/') b = p + 1; char *o = td()->ultima; int i = 0; for (; b[i] && b[i] != '.' && i < 31; i++) o[i] = (char)b[i]; o[i] = 0; }
HMODULE WINAPI LoadLibraryExW(LPCWSTR n, HANDLE f, DWORD fl) {
    if (!n || !*n) FAIL(ERROR_MOD_NOT_FOUND, 0);
    ultima(n);
    if (fl & (LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE | LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE)) {
        WCHAR *p = fullpath(n); char *u = upath(p); for (Mod *m = g_mods; m; m = m->next) if (!_wcsicmp(m->path, p)) return (HMODULE)m->base;
        Mod *m = u && exists(u) ? map_image(u, p, 2) : 0; if (m) { m->inited = 2; m->tls = -1; } xfree(p); xfree(u); if (!m) SetLastError(ERROR_FILE_NOT_FOUND); return m ? (HMODULE)m->base : 0;
    }
    mlock(); int miss = g_missing; Mod *m = load(n, 0, 0); int bad = g_missing > miss, ok = !m || init_mod(m); munlock_();
    if (bad && !uenv("OSU_FORZA")) LOG("[osu] %S caricata con funzioni mancanti", n);
    if (!m) return 0;
    if (!ok || m->inited == 4) { SetLastError(ERROR_DLL_INIT_FAILED); return 0; }
    return (HMODULE)m->base;
}
HMODULE WINAPI LoadLibraryW(LPCWSTR n) { return LoadLibraryExW(n, 0, 0); }
HMODULE WINAPI LoadLibraryExA(LPCSTR n, HANDLE f, DWORD fl) { WCHAR *w = A2W(n); HMODULE h = LoadLibraryExW(w, f, fl); xfree(w); return h; }
HMODULE WINAPI LoadLibraryA(LPCSTR n) { return LoadLibraryExA(n, 0, 0); }
HMODULE WINAPI LoadPackagedLibrary(LPCWSTR n, DWORD r) { return LoadLibraryW(n); }
// Una libreria lasciata da tutti resta in memoria (qualcuno potrebbe tornare a usarla), ma alla fine del
// programma non la si ferma: in Windows si sarebbe fermata qui, quando cio' che usa c'era ancora.
BOOL WINAPI FreeLibrary(HMODULE h) { for (Mod *m = g_mods; m; m = m->next) if (m->base == (u8 *)((ULONG_PTR)h & ~(ULONG_PTR)3) && !m->builtin && m->base != g_exe) { InterlockedDecrement((LONG *)&m->refs); break; } return TRUE; }
void WINAPI FreeLibraryAndExitThread(HMODULE h, DWORD c) { ExitThread(c); }
BOOL WINAPI DisableThreadLibraryCalls(HMODULE h) { return TRUE; }
BOOL WINAPI SetDllDirectoryW(LPCWSTR p) { WCHAR *v = dll_dir; dll_dir = p && *p ? wdup(p) : 0; xfree(v); return TRUE; }
BOOL WINAPI SetDllDirectoryA(LPCSTR p) { return TRUE; }
BOOL WINAPI SetDefaultDllDirectories(DWORD f) { return TRUE; }
HMODULE WINAPI GetModuleHandleW(LPCWSTR n) {
    if (!n) return (HMODULE)g_exe;
    ultima(n); const WCHAR *b = n; for (const WCHAR *p = n; *p; p++) if (*p == '\\' || *p == '/') b = p + 1;
    WCHAR leaf[260]; int k = 0; while (b[k] && k < 250) { leaf[k] = b[k]; k++; } leaf[k] = 0; if (!wcschr(leaf, '.')) wcscat(leaf, L".dll");
    for (Mod *m = g_mods; m; m = m->next) if (!_wcsicmp(m->name, leaf)) return (HMODULE)m->base;
    if (!_wcsicmp(leaf, L"kernel32.dll") || !_wcsicmp(leaf, L"ntdll.dll") || !_wcsicmp(leaf, L"kernelbase.dll")) return (HMODULE)load(leaf, 0, 0)->base;
    FAIL(ERROR_MOD_NOT_FOUND, 0);
}
HMODULE WINAPI GetModuleHandleA(LPCSTR n) { if (!n) return (HMODULE)g_exe; WCHAR *w = A2W(n); HMODULE h = GetModuleHandleW(w); xfree(w); return h; }
BOOL WINAPI GetModuleHandleExW(DWORD f, LPCWSTR n, HMODULE *h) { if (f & GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS) { Mod *m = mod_of((void *)n); *h = m ? (HMODULE)m->base : (u8 *)n >= g_self && (u8 *)n < g_self + nth(g_self)->OptionalHeader.SizeOfImage ? (HMODULE)g_self : 0; } else *h = GetModuleHandleW(n); if (*h && !(f & GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT)) for (Mod *m = g_mods; m; m = m->next) if (m->base == (u8 *)*h) InterlockedExchangeAdd((LONG *)&m->refs, f & GET_MODULE_HANDLE_EX_FLAG_PIN ? 1 << 20 : 1); return !!*h; }
BOOL WINAPI GetModuleHandleExA(DWORD f, LPCSTR n, HMODULE *h) { if (f & GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS || !n) return GetModuleHandleExW(f, (LPCWSTR)n, h); WCHAR *w = A2W(n); BOOL r = GetModuleHandleExW(f, w, h); xfree(w); return r; }
DWORD WINAPI GetModuleFileNameW(HMODULE h, LPWSTR o, DWORD n) {
    Mod *m = by_base(h); const WCHAR *p = m ? m->path : L""; DWORD l = wcslen(p); if (!m) FAIL(ERROR_MOD_NOT_FOUND, 0);
    if (!n) return 0; if (l >= n) { memcpy(o, p, (n - 1) * 2); o[n - 1] = 0; FAIL(ERROR_INSUFFICIENT_BUFFER, n); } wcscpy(o, p); SetLastError(0); return l;
}
DWORD WINAPI GetModuleFileNameA(HMODULE h, LPSTR o, DWORD n) { WCHAR w[1024]; if (!GetModuleFileNameW(h, w, 1024)) return 0; char *a = W2A(w); DWORD l = strlen(a); if (l >= n) { if (n) { memcpy(o, a, n - 1); o[n - 1] = 0; } l = n; } else strcpy(o, a); xfree(a); return l; }
DWORD WINAPI GetModuleFileNameExW(HANDLE p, HMODULE h, LPWSTR o, DWORD n) { return GetModuleFileNameW(h, o, n); }
DWORD WINAPI K32GetModuleFileNameExW(HANDLE p, HMODULE h, LPWSTR o, DWORD n) { return GetModuleFileNameW(h, o, n); }
// psapi: i moduli del processo stesso (Delphi carica queste funzioni una per una e non controlla se mancano).
static Mod *mod_h(HMODULE h) { u8 *b = h ? (u8 *)h : g_exe; for (Mod *m = g_mods; m; m = m->next) if (m->base == b) return m; return 0; }
DWORD WINAPI GetModuleFileNameExA(HANDLE p, HMODULE h, LPSTR o, DWORD n) { return GetModuleFileNameA(h, o, n); } DWORD WINAPI K32GetModuleFileNameExA(HANDLE p, HMODULE h, LPSTR o, DWORD n) { return GetModuleFileNameA(h, o, n); }
DWORD WINAPI GetModuleBaseNameW(HANDLE p, HMODULE h, LPWSTR o, DWORD n) { WCHAR t[600]; if (!n || !GetModuleFileNameW(h, t, 600)) return 0; WCHAR *b = t; for (WCHAR *q = t; *q; q++) if (*q == '\\' || *q == '/') b = q + 1; lstrcpynW(o, b, n); return lstrlenW(o); } DWORD WINAPI K32GetModuleBaseNameW(HANDLE p, HMODULE h, LPWSTR o, DWORD n) { return GetModuleBaseNameW(p, h, o, n); }
DWORD WINAPI GetModuleBaseNameA(HANDLE p, HMODULE h, LPSTR o, DWORD n) { WCHAR t[600]; if (!n || !GetModuleBaseNameW(p, h, t, 600)) return 0; int k = WideCharToMultiByte(CP_ACP, 0, t, -1, o, n, 0, 0); if (!k) { o[n - 1] = 0; return n - 1; } return k - 1; } DWORD WINAPI K32GetModuleBaseNameA(HANDLE p, HMODULE h, LPSTR o, DWORD n) { return GetModuleBaseNameA(p, h, o, n); }
BOOL WINAPI EnumProcessModules(HANDLE p, HMODULE *o, DWORD cb, LPDWORD need) { DWORD k = 0; Mod *e = mod_h(0); if (e) { if ((k + 1) * sizeof *o <= cb) o[k] = (HMODULE)e->base; k++; } for (Mod *m = g_mods; m; m = m->next) if (m != e) { if ((k + 1) * sizeof *o <= cb) o[k] = (HMODULE)m->base; k++; } if (need) *need = k * sizeof *o; return TRUE; } BOOL WINAPI K32EnumProcessModules(HANDLE p, HMODULE *o, DWORD cb, LPDWORD need) { return EnumProcessModules(p, o, cb, need); }
BOOL WINAPI EnumProcessModulesEx(HANDLE p, HMODULE *o, DWORD cb, LPDWORD need, DWORD f) { return EnumProcessModules(p, o, cb, need); } BOOL WINAPI K32EnumProcessModulesEx(HANDLE p, HMODULE *o, DWORD cb, LPDWORD need, DWORD f) { return EnumProcessModules(p, o, cb, need); }
typedef struct { LPVOID lpBaseOfDll; DWORD SizeOfImage; LPVOID EntryPoint; } OsuModInfo;
BOOL WINAPI GetModuleInformation(HANDLE p, HMODULE h, OsuModInfo *i, DWORD cb) { Mod *m = mod_h(h); if (!m || cb < sizeof *i) FAIL(ERROR_INVALID_HANDLE, FALSE); IMAGE_NT_HEADERS *nt = (void *)(m->base + ((IMAGE_DOS_HEADER *)m->base)->e_lfanew); i->lpBaseOfDll = m->base; i->SizeOfImage = m->size; i->EntryPoint = nt->OptionalHeader.AddressOfEntryPoint ? m->base + nt->OptionalHeader.AddressOfEntryPoint : 0; return TRUE; } BOOL WINAPI K32GetModuleInformation(HANDLE p, HMODULE h, OsuModInfo *i, DWORD cb) { return GetModuleInformation(p, h, i, cb); }
DWORD WINAPI GetMappedFileNameW(HANDLE p, LPVOID a, LPWSTR o, DWORD n) { Mod *m = mod_of(a); if (!m || !n) FAIL(ERROR_FILE_INVALID, 0); return GetModuleFileNameW((HMODULE)m->base, o, n); } DWORD WINAPI K32GetMappedFileNameW(HANDLE p, LPVOID a, LPWSTR o, DWORD n) { return GetMappedFileNameW(p, a, o, n); }
DWORD WINAPI GetMappedFileNameA(HANDLE p, LPVOID a, LPSTR o, DWORD n) { Mod *m = mod_of(a); if (!m || !n) FAIL(ERROR_FILE_INVALID, 0); return GetModuleFileNameA((HMODULE)m->base, o, n); } DWORD WINAPI K32GetMappedFileNameA(HANDLE p, LPVOID a, LPSTR o, DWORD n) { return GetMappedFileNameA(p, a, o, n); }
BOOL WINAPI EnumDeviceDrivers(LPVOID *o, DWORD cb, LPDWORD need) { if (need) *need = 0; return TRUE; } BOOL WINAPI K32EnumDeviceDrivers(LPVOID *o, DWORD cb, LPDWORD need) { if (need) *need = 0; return TRUE; }
DWORD WINAPI GetDeviceDriverBaseNameW(LPVOID b, LPWSTR o, DWORD n) { FAIL(ERROR_INVALID_HANDLE, 0); } DWORD WINAPI GetDeviceDriverBaseNameA(LPVOID b, LPSTR o, DWORD n) { FAIL(ERROR_INVALID_HANDLE, 0); } DWORD WINAPI GetDeviceDriverFileNameW(LPVOID b, LPWSTR o, DWORD n) { FAIL(ERROR_INVALID_HANDLE, 0); } DWORD WINAPI GetDeviceDriverFileNameA(LPVOID b, LPSTR o, DWORD n) { FAIL(ERROR_INVALID_HANDLE, 0); }
BOOL WINAPI QueryWorkingSet(HANDLE p, PVOID o, DWORD cb) { FAIL(ERROR_NOT_SUPPORTED, FALSE); } BOOL WINAPI InitializeProcessForWsWatch(HANDLE p) { return TRUE; }
// Le nostre librerie hanno tutte lo stesso indirizzo: per una funzione chiesta con il numero si guarda da
// quale la vuole chi chiama, nella sua tabella delle librerie caricate all'ultimo momento.
static const char *ritardata(Mod *m, int ord) {
    if (!m || m->builtin) return 0; u8 *b = m->base; IMAGE_DATA_DIRECTORY d = nth(b)->OptionalHeader.DataDirectory[13]; if (!d.VirtualAddress) return 0; const char *poi = 0;
    for (IMAGE_DELAYLOAD_DESCRIPTOR *i = (void *)(b + d.VirtualAddress); i->DllNameRVA; i++) {
        if (!(i->Attributes.AllAttributes & 1)) continue; const char *dn = (char *)(b + i->DllNameRVA); if (!ordname(dn, ord)) continue;
        IMAGE_THUNK_DATA *n = (void *)(b + i->ImportNameTableRVA), *a = (void *)(b + i->ImportAddressTableRVA);
        for (; n->u1.AddressOfData; n++, a++) if (IMAGE_SNAP_BY_ORDINAL(n->u1.Ordinal) && (int)IMAGE_ORDINAL(n->u1.Ordinal) == ord) { u8 *f = (u8 *)(ULONG_PTR)a->u1.Function; if (f >= b && f < b + m->size) return ordname(dn, ord); poi = ordname(dn, ord); } // non ancora trovata
    }
    return poi;
}
FARPROC WINAPI GetProcAddress(HMODULE h, LPCSTR n) {
    Mod *m = by_base(h); if (!m) { if ((u8 *)h == g_self) { static Mod s; s.base = g_self; s.builtin = 1; m = &s; } else FAIL(ERROR_MOD_NOT_FOUND, 0); }
    // Tutte le nostre librerie stanno nella stessa immagine: per un numero conta l'ultima che il programma ha nominato.
    if (ISRES(n) && m->builtin) { Tdata *t = td(); const char *r = ritardata(mod_of(__builtin_return_address(0)), (int)(ULONG_PTR)n); n = r ? r : t->ultima[0] ? ordname(t->ultima, (int)(ULONG_PTR)n) : 0; if (!n) FAIL(ERROR_PROC_NOT_FOUND, 0); }
    void *p = ISRES(n) ? (m->builtin ? 0 : exp_find(m, 0, (int)(ULONG_PTR)n, 0))   : resolve(m, "", n, 0);
    if (!p && m->builtin && in_ritardo(0, n)) p = riserva(n);
#ifdef TRACCIA
    if (uenv("TRACCIA")) LOG("GetProcAddress %s -> %p", ISRES(n) ? "#" : n, p); if (p && m->builtin && !ISRES(n)) p = traced(n, p);
#endif
    if (!p) SetLastError(ERROR_PROC_NOT_FOUND); return (FARPROC)p;
}

// ---------------- risorse ----------------
typedef IMAGE_RESOURCE_DIRECTORY RD; typedef IMAGE_RESOURCE_DIRECTORY_ENTRY RE;
static u8 *rroot(HMODULE h, u8 **b) { *b = h ? (u8 *)((ULONG_PTR)h & ~(ULONG_PTR)3) : g_exe; IMAGE_NT_HEADERS *t = nth(*b); IMAGE_DATA_DIRECTORY d = t->OptionalHeader.Magic == 0x10B ? ((IMAGE_NT_HEADERS32 *)t)->OptionalHeader.DataDirectory[2] : ((IMAGE_NT_HEADERS64 *)t)->OptionalHeader.DataDirectory[2]; return d.VirtualAddress ? *b + d.VirtualAddress : 0; }
static RE *rfind(u8 *root, RD *d, const WCHAR *k) {
    RE *e = (RE *)(d + 1); int nn = d->NumberOfNamedEntries, ni = d->NumberOfIdEntries; int id = -1;
    if (ISRES(k)) id = (int)(ULONG_PTR)k; else if (*k == '#') { id = 0; for (const WCHAR *p = k + 1; *p; p++) id = id * 10 + *p - '0'; }
    if (id >= 0) { for (int i = nn; i < nn + ni; i++) if ((int)e[i].Id == id) return e + i; return 0; }
    for (int i = 0; i < nn; i++) { IMAGE_RESOURCE_DIR_STRING_U *s = (void *)(root + e[i].NameOffset); if (s->Length == wcslen(k) && !_wcsnicmp(s->NameString, k, s->Length)) return e + i; }
    return 0;
}
HRSRC WINAPI FindResourceExW(HMODULE h, LPCWSTR t, LPCWSTR n, WORD lang) {
    u8 *b, *r = rroot(h, &b); if (!r) FAIL(ERROR_RESOURCE_DATA_NOT_FOUND, 0);
    RE *e = rfind(r, (RD *)r, t); if (!e || !e->DataIsDirectory) FAIL(ERROR_RESOURCE_TYPE_NOT_FOUND, 0);
    e = rfind(r, (RD *)(r + e->OffsetToDirectory), n); if (!e) FAIL(ERROR_RESOURCE_NAME_NOT_FOUND, 0);
    if (e->DataIsDirectory) { // lingua: quella chiesta, poi quella del sistema, inglese, neutra, la prima
        RD *d = (RD *)(r + e->OffsetToDirectory); RE *l = (RE *)(d + 1); int c = d->NumberOfIdEntries + d->NumberOfNamedEntries, best = 0, bs = -1; if (!c) return 0;
        static const WORD lin[] = { 0x410, 0x809, 0x40C, 0x816, 0xC0A }; int qui = lin[osu_lin()];
        for (int i = 0; i < c; i++) { int id = l[i].Id, s = id == lang && lang ? 9 : id && (id & 0x3FF) == (qui & 0x3FF) ? (id == qui || id == 0x409 || id == 0x40A ? 6 : 5) : id == 0 ? 4 : id == 0x409 ? 3 : (id & 0x3FF) == 9 ? 2 : 0; if (s > bs) { bs = s; best = i; } }
        e = l + best;
    }
    return (HRSRC)(r + e->OffsetToData);
}
HRSRC WINAPI FindResourceW(HMODULE h, LPCWSTR n, LPCWSTR t) { return FindResourceExW(h, t, n, 0); }
HRSRC WINAPI FindResourceExA(HMODULE h, LPCSTR t, LPCSTR n, WORD l) { WCHAR *wn = A2Wr(n), *wt = A2Wr(t); HRSRC r = FindResourceExW(h, wt, wn, l); FREEr(wn); FREEr(wt); return r; }
HRSRC WINAPI FindResourceA(HMODULE h, LPCSTR n, LPCSTR t) { return FindResourceExA(h, t, n, 0); }
HGLOBAL WINAPI LoadResource(HMODULE h, HRSRC r) { if (!r) return 0; u8 *b; rroot(h, &b); return b + ((IMAGE_RESOURCE_DATA_ENTRY *)r)->OffsetToData; }
LPVOID WINAPI LockResource(HGLOBAL g) { return g; }
BOOL WINAPI FreeResource(HGLOBAL g) { return FALSE; }
DWORD WINAPI SizeofResource(HMODULE h, HRSRC r) { return r ? ((IMAGE_RESOURCE_DATA_ENTRY *)r)->Size : 0; }
void *res_find(HMODULE m, const WCHAR *t, const WCHAR *n, int lang, DWORD *size) { HRSRC r = FindResourceExW(m, t, n, (WORD)lang); if (!r) return 0; if (size) *size = SizeofResource(m, r); return LoadResource(m, r); }
BOOL WINAPI EnumResourceNamesW(HMODULE h, LPCWSTR t, ENUMRESNAMEPROCW f, LONG_PTR p) {
    u8 *b, *r = rroot(h, &b); if (!r) return FALSE; RE *e = rfind(r, (RD *)r, t); if (!e) return FALSE; RD *d = (RD *)(r + e->OffsetToDirectory); e = (RE *)(d + 1);
    for (int i = 0; i < d->NumberOfIdEntries + d->NumberOfNamedEntries; i++) { WCHAR nm[256]; LPWSTR k; if (e[i].NameIsString) { IMAGE_RESOURCE_DIR_STRING_U *s = (void *)(r + e[i].NameOffset); memcpy(nm, s->NameString, s->Length * 2); nm[s->Length] = 0; k = nm; } else k = MAKEINTRESOURCEW(e[i].Id); if (!f(h, t, k, p)) break; }
    return TRUE;
}
static const WCHAR *strres(HMODULE h, UINT id, int *len) {
    u16 *p = res_find(h, MAKEINTRESOURCEW(6), MAKEINTRESOURCEW((id >> 4) + 1), 0, 0); if (!p) return 0;
    for (UINT i = 0; i < (id & 15); i++) p += *p + 1; *len = *p; return *p ? (WCHAR *)(p + 1) : 0;
}
int WINAPI LoadStringW(HINSTANCE h, UINT id, LPWSTR o, int n) { int l = 0; const WCHAR *s = strres(h, id, &l); if (!n) { *(const WCHAR **)o = s; return l; } if (!s) { *o = 0; return 0; } if (l > n - 1) l = n - 1; memcpy(o, s, l * 2); o[l] = 0; return l; }
int WINAPI LoadStringA(HINSTANCE h, UINT id, LPSTR o, int n) { int l = 0; const WCHAR *s = strres(h, id, &l); if (n > 0) *o = 0; if (!s || n < 1) return 0; int r = WideCharToMultiByte(0, 0, s, l, o, n - 1, 0, 0); if (!r && l) r = n - 1; o[r] = 0; return r; }
