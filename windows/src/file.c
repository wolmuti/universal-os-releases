// Percorsi, file, cartelle, ambiente, tempo, processi, console.
#include "osu.h"

// ---------------- percorsi ----------------
// C: e' la cartella Windows dell'utente, D: i dati condivisi, Z: tutto il sistema.
static char *croot; static WCHAR *cwd; static Lock cl;
static int kstat(const char *u, KStat *s) { return (int)sys2(S_STAT, P(u), P(s)); }
static void mkdirs(char *p) { for (char *q = p + 1; *q; q++) if (*q == '/') { *q = 0; sys2(S_MKDIR, P(p), 0755); *q = '/'; } sys2(S_MKDIR, P(p), 0755); }
void paths_init(void) {
    char *h = uenv("HOME"); if (!h) h = "/home/utente"; croot = xmalloc(strlen(h) + 16); strcpy(croot, h); strcat(croot, "/Windows");
    KStat s; char b[512]; sfA(b, sizeof b, "%s/Users/utente/AppData/Local/Temp", croot); // l'ultima: se c'e', ci sono tutte
    if (kstat(b, &s) < 0) { static const char *const d[] = { "Windows/System32", "Windows/Fonts", "Windows/Temp", "Program Files", "Program Files (x86)", "ProgramData", "Users/utente/Desktop", "Users/utente/Documents", "Users/utente/AppData/Roaming", "Users/utente/AppData/Local/Temp" }; for (int i = 0; i < LEN(d); i++) { sfA(b, sizeof b, "%s/%s", croot, d[i]); mkdirs(b); } }
    // Documenti e le altre sono quelle di Wolmuti OS. Una cartella vera, se non e' vuota, resta com'e'.
    static const char *const l[][2] = { { "Documents", "Documenti" }, { "Pictures", "Immagini" }, { "Music", "Musica" }, { "Downloads", "Scaricati" } };
    for (int i = 0; i < LEN(l); i++) { char t[64]; sfA(b, sizeof b, "%s/Users/utente/%s", croot, l[i][0]); sfA(t, sizeof t, "/dati/%s", l[i][1]); if (sys2(S_SYMLINK, P(t), P(b)) < 0 && sys1(S_RMDIR, P(b)) >= 0) sys2(S_SYMLINK, P(t), P(b)); }
    // I caratteri del sistema, con i nomi dei file di Windows: Inkscape e altri li cercano nella cartella, e senza nemmeno uno si chiudono.
    static const char *const ca[][2] = { { "dejavu/DejaVuSans", "DejaVuSans" }, { "inter/Inter-Regular", "Inter-Regular" }, { "inter/Inter-Bold", "Inter-Bold" }, { "inter/Inter-Italic", "Inter-Italic" }, { "inter/Inter-BoldItalic", "Inter-BoldItalic" }, { "liberation/LiberationMono-Regular", "cour" }, { "liberation/LiberationMono-Bold", "courbd" }, { "liberation/LiberationMono-Italic", "couri" }, { "liberation/LiberationMono-BoldItalic", "courbi" }, { "liberation/LiberationSerif-Regular", "times" }, { "liberation/LiberationSerif-Bold", "timesbd" }, { "liberation/LiberationSerif-Italic", "timesi" }, { "liberation/LiberationSerif-BoldItalic", "timesbi" }, { "liberation/LiberationSans-Bold", "arialbd" }, { "liberation/LiberationSans-Italic", "ariali" }, { "liberation/LiberationSans-BoldItalic", "arialbi" }, { "liberation/LiberationSans-Regular", "arial" } }; // l'ultimo: se c'e', ci sono tutti
    sfA(b, sizeof b, "%s/Windows/Fonts/arial.ttf", croot); if (kstat(b, &s) < 0) for (int i = 0; i < LEN(ca); i++) { char t[96]; sfA(b, sizeof b, "%s/Windows/Fonts/%s.ttf", croot, ca[i][1]); sfA(t, sizeof t, "/usr/share/fonts/truetype/%s.ttf", ca[i][0]); sys2(S_SYMLINK, P(t), P(b)); }
    i64 r = sys2(79, P(b), sizeof b); if (r > 0) cwd = wpath(b); else cwd = wdup(L"C:\\");
    if (cwd[1] == ':' && !cwd[2]) { WCHAR *c = xmalloc(8); wcscpy(c, cwd); wcscat(c, L"\\"); cwd = c; }
}
WCHAR *wpath(const char *u) {
    int n = strlen(croot); const char *rest = u; const WCHAR *d = L"Z:";
    char ab[1024]; if (*u != '/') { i64 r = sys2(79, P(ab), sizeof ab); if (r > 0) { strcat(ab, "/"); strncat(ab, u, 1000 - strlen(ab)); u = rest = ab; } }
    if (!strncmp(u, croot, n) && (u[n] == '/' || !u[n])) { d = L"C:"; rest = u + n; } else if (!strncmp(u, "/dati", 5) && (u[5] == '/' || !u[5])) { d = L"D:"; rest = u + 5; } else if (!strncmp(u, "/rete/", 6)) { d = L"\\"; rest = u + 5; }
    WCHAR *w = U2W(rest), *o = xmalloc((wcslen(w) + 4) * 2); wcscpy(o, d); wcscat(o, w); for (WCHAR *p = o; *p; p++) if (*p == '/') *p = '\\'; if (!w[0]) wcscat(o, L"\\"); xfree(w); return o;
}
WCHAR *fullpath(const WCHAR *w) {
    if (!wcsncmp(w, L"\\\\?\\", 4) || !wcsncmp(w, L"\\\\.\\", 4)) { w += 4; if (!wcsncmp(w, L"UNC\\", 4)) { WCHAR *t = xmalloc((wcslen(w) + 4) * 2); wcscpy(t, L"\\\\"); wcscat(t, w + 4); WCHAR *r = fullpath(t); xfree(t); return r; } }
    WCHAR *o = xmalloc((wcslen(w) + wcslen(cwd) + 8) * 2); int k, root;
    if ((w[0] == '\\' || w[0] == '/') && (w[1] == '\\' || w[1] == '/')) { o[0] = o[1] = '\\'; k = 2; w += 2; while (*w && *w != '\\' && *w != '/') o[k++] = *w++; if (*w) { o[k++] = '\\'; w++; while (*w && *w != '\\' && *w != '/') o[k++] = *w++; } root = k; if (*w) w++; }
    else if (w[0] && w[1] == ':') {
        o[0] = upW(w[0]); o[1] = ':'; k = 2; root = 2; w += 2;
        if (*w != '\\' && *w != '/' && upW(cwd[0]) == o[0] && cwd[1] == ':') { wcscpy(o, cwd); k = wcslen(o); while (k > 2 && o[k - 1] == '\\') k--; }
    } else if (w[0] == '\\' || w[0] == '/') { if (cwd[1] == ':') { o[0] = cwd[0]; o[1] = ':'; k = root = 2; } else { o[0] = 'C'; o[1] = ':'; k = root = 2; } }
    else { wcscpy(o, cwd); k = wcslen(o); while (k && o[k - 1] == '\\') k--; if (cwd[1] == ':') root = 2; else { root = 2; while (o[root] && o[root] != '\\') root++; if (o[root]) root++; while (o[root] && o[root] != '\\') root++; } }
    int trail = 0;
    while (*w) {
        while (*w == '\\' || *w == '/') w++; if (!*w) { trail = 1; break; }
        const WCHAR *e = w; while (*e && *e != '\\' && *e != '/') e++; int n = (int)(e - w);
        if (n == 1 && w[0] == '.') ; else if (n == 2 && w[0] == '.' && w[1] == '.') { while (k > root && o[k - 1] != '\\') k--; if (k > root) k--; }
        else { o[k++] = '\\'; memcpy(o + k, w, n * 2); k += n; if (!*e) while (k > root + 1 && (o[k - 1] == ' ' || (o[k - 1] == '.' && o[k - 2] != '\\'))) k--; }
        w = e;
    }
    if (k == root || trail) o[k++] = '\\'; o[k] = 0; return o;
}
typedef struct { u64 ino, off; u16 len; u8 type; char name[]; } __attribute__((packed)) Dent;
static int uicmp(const char *a, const char *b) { if (!_stricmp(a, b)) return 0; int hi = 0; for (const char *p = a; *p; p++) if (*p & 0x80) hi = 1; if (!hi) return 1; WCHAR *x = U2W(a), *y = U2W(b); int r = _wcsicmp(x, y); xfree(x); xfree(y); return r; }
// Cerca una voce ignorando maiuscole e minuscole; scrive in `name` il nome vero.
static int ifind(const char *dir, char *name) {
    i64 fd = sys3(S_OPEN, P(dir), 0x90000, 0); if (fd < 0) return 0; char *b = xmalloc(32768); int ok = 0; i64 n;
    while (!ok && (n = sys3(S_GETDENTS64, fd, P(b), 32768)) > 0) for (i64 o = 0; o < n;) { Dent *d = (Dent *)(b + o); if (strlen(d->name) <= strlen(name) + 8 && !uicmp(name, d->name)) { strcpy(name, d->name); ok = 1; break; } o += d->len; }
    xfree(b); sys1(S_CLOSE, fd); return ok;
}
static int is_dev(const WCHAR *w) { const WCHAR *b = w; for (const WCHAR *p = w; *p; p++) if (*p == '\\' || *p == '/') b = p + 1; return !_wcsicmp(b, L"nul") || !_wcsicmp(b, L"nul:") ? 1 : !_wcsicmp(b, L"con") || !_wcsicmp(b, L"conin$") || !_wcsicmp(b, L"conout$") ? 2 : 0; }
char *upath(const WCHAR *w) {
    if (!w || !*w) return 0;
    int dv = is_dev(w); if (dv) { char *r = xmalloc(16); strcpy(r, dv == 1 ? "/dev/null" : "/dev/tty"); return r; }
    WCHAR *f = fullpath(w); char *r; const WCHAR *rest; const char *base;
    if (f[1] == ':') { rest = f + 2; if (f[0] == 'C') base = croot; else if (f[0] == 'D') base = "/dati"; else if (f[0] == 'Z') base = ""; else { xfree(f); return 0; } } else { base = "/rete"; rest = f + 1; }
    char *t = W2U(rest); for (char *p = t; *p; p++) if (*p == '\\') *p = '/';
    int l = strlen(t); while (l > 1 && t[l - 1] == '/') t[--l] = 0; if (l == 1 && *base) t[0] = 0;
    int bl = strlen(base); r = xmalloc(bl + l + 32); strcpy(r, base); strcat(r, t); xfree(f); xfree(t);
    KStat s; if (kstat(r, &s) >= 0) return r;
    // Pezzo per pezzo, con le maiuscole come stanno davvero sul disco.
    char *p = r + bl;
    while (*p) {
        char *e = p + 1; while (*e && *e != '/') e++; char sv = *e; *e = 0;
        if (kstat(r, &s) < 0) { char nm[400]; if (strlen(p + 1) < 256) { strcpy(nm, p + 1); *p = 0; int ok = ifind(*r ? r : "/", nm); *p = '/'; if (!ok) { *e = sv; return r; } if (strlen(nm) == (size_t)(e - p - 1)) memcpy(p + 1, nm, e - p - 1); else { char *q = xmalloc(strlen(r) + strlen(nm) + strlen(e + 1) + 40); *p = 0; strcpy(q, r); strcat(q, "/"); strcat(q, nm); int at = strlen(q); if (sv) { strcat(q, "/"); strcat(q, e + 1); } xfree(r); r = q; p = r + at; continue; } } }
        *e = sv; p = e;
    }
    return r;
}
DWORD kerr(i64 r) { switch (-r) { case 2: return ERROR_FILE_NOT_FOUND; case 20: return ERROR_PATH_NOT_FOUND; case 13: case 1: case 21: return ERROR_ACCESS_DENIED; case 17: return ERROR_ALREADY_EXISTS; case 39: return ERROR_DIR_NOT_EMPTY; case 28: return ERROR_DISK_FULL; case 30: return ERROR_WRITE_PROTECT; case 9: return ERROR_INVALID_HANDLE; case 32: return ERROR_BROKEN_PIPE; case 12: return ERROR_NOT_ENOUGH_MEMORY; case 22: return ERROR_INVALID_PARAMETER; case 36: return ERROR_FILENAME_EXCED_RANGE; case 24: return ERROR_TOO_MANY_OPEN_FILES; default: return ERROR_GEN_FAILURE; } }
#define AW1(ret, name, call) { WCHAR *w = A2W(name); ret r = call; DWORD e = GetLastError(); xfree(w); SetLastError(e); return r; }

// ---------------- file ----------------
static HANDLE std_[3];
static HANDLE con_file(int fd) { Obj *o = onew(O_FILE); o->fd = fd; HANDLE h = hnew(o); return h; }
void file_init(void) { for (int i = 0; i < 3; i++) if (sys2(S_FCNTL, i, 1) >= 0) std_[i] = con_file(i); u8 *pp = *(u8 **)(peb() + (RVA64 ? 0x20 : 0x10)); }
HANDLE WINAPI GetStdHandle(DWORD n) { int i = -10 - (int)n; return i >= 0 && i < 3 ? std_[i] : INVALID_HANDLE_VALUE; }
BOOL WINAPI SetStdHandle(DWORD n, HANDLE h) { int i = -10 - (int)n; if (i >= 0 && i < 3) std_[i] = h; return TRUE; }
int hfd(HANDLE h) { Obj *o = hget(h, O_FILE); return o ? o->fd : -1; }
HANDLE fd_handle(int fd) { return con_file(fd); }
HANDLE WINAPI CreateFileW(LPCWSTR n, DWORD acc, DWORD sh, LPSECURITY_ATTRIBUTES sa, DWORD disp, DWORD fl, HANDLE t) {
    if (!n) FAIL(ERROR_PATH_NOT_FOUND, INVALID_HANDLE_VALUE);
    if (e_tubo(n)) return tubo_apri(n, fl);
    char *u = upath(n); if (!u) FAIL(ERROR_PATH_NOT_FOUND, INVALID_HANDLE_VALUE);
    int wr = !!(acc & (GENERIC_WRITE | GENERIC_ALL | FILE_WRITE_DATA | FILE_APPEND_DATA)), rd = !!(acc & (GENERIC_READ | GENERIC_ALL | FILE_READ_DATA | GENERIC_EXECUTE)); KStat s; int ex = kstat(u, &s) >= 0;
    if (ex && (s.mode & 0xF000) == 0x4000) { if (!(fl & FILE_FLAG_BACKUP_SEMANTICS)) { xfree(u); FAIL(ERROR_ACCESS_DENIED, INVALID_HANDLE_VALUE); } wr = 0; }
    if (disp == CREATE_NEW && ex) { xfree(u); FAIL(ERROR_FILE_EXISTS, INVALID_HANDLE_VALUE); }
    if ((disp == OPEN_EXISTING || disp == TRUNCATE_EXISTING) && !ex) { char *sl = strrchr(u, '/'); DWORD e = ERROR_FILE_NOT_FOUND; if (sl && sl > u) { *sl = 0; if (kstat(u, &s) < 0) e = ERROR_PATH_NOT_FOUND; } xfree(u); FAIL(e, INVALID_HANDLE_VALUE); }
    int f = 0x80000 | (wr ? 2 : 0);
    if (disp == CREATE_ALWAYS) f |= 0x240; else if (disp == CREATE_NEW) f |= 0xC0; else if (disp == OPEN_ALWAYS) f |= 0x40; else if (disp == TRUNCATE_EXISTING) f |= 0x200;
    i64 fd = sys3(S_OPEN, P(u), f, 0666); if (fd == -13 && wr && rd == 0) fd = sys3(S_OPEN, P(u), f & ~3 | 1, 0666);
    if (fd < 0) { xfree(u); if (fd == -2) FAIL(ERROR_PATH_NOT_FOUND, INVALID_HANDLE_VALUE); FAIL(kerr(fd), INVALID_HANDLE_VALUE); }
    Obj *o = onew(O_FILE); o->fd = (int)fd; o->name = fullpath(n); o->append = (acc & FILE_APPEND_DATA) && !(acc & (GENERIC_WRITE | FILE_WRITE_DATA)); o->del = !!(fl & FILE_FLAG_DELETE_ON_CLOSE); xfree(u);
    HANDLE h = hnew(o); SetLastError(ex && (disp == CREATE_ALWAYS || disp == OPEN_ALWAYS) ? ERROR_ALREADY_EXISTS : 0); return h;
}
HANDLE WINAPI CreateFileA(LPCSTR n, DWORD a, DWORD s, LPSECURITY_ATTRIBUTES sa, DWORD d, DWORD f, HANDLE t) AW1(HANDLE, n, CreateFileW(w, a, s, sa, d, f, t))
HANDLE WINAPI CreateFile2(LPCWSTR n, DWORD a, DWORD s, DWORD d, LPCREATEFILE2_EXTENDED_PARAMETERS p) { return CreateFileW(n, a, s, 0, d, p ? p->dwFileFlags | p->dwFileAttributes : 0, 0); }
HFILE WINAPI _lopen(LPCSTR n, int m) { HANDLE h = CreateFileA(n, (m & 3) == 0 ? GENERIC_READ : (m & 3) == 1 ? GENERIC_WRITE : GENERIC_READ | GENERIC_WRITE, 3, 0, OPEN_EXISTING, 0, 0); return (HFILE)(LONG_PTR)h; }
HFILE WINAPI _lcreat(LPCSTR n, int m) { return (HFILE)(LONG_PTR)CreateFileA(n, GENERIC_READ | GENERIC_WRITE, 3, 0, CREATE_ALWAYS, 0, 0); }
HFILE WINAPI _lclose(HFILE h) { CloseHandle((HANDLE)(LONG_PTR)h); return 0; }
UINT WINAPI _lread(HFILE h, LPVOID b, UINT n) { DWORD r = 0; return ReadFile((HANDLE)(LONG_PTR)h, b, n, &r, 0) ? r : HFILE_ERROR; }
UINT WINAPI _lwrite(HFILE h, LPCCH b, UINT n) { DWORD r = 0; return WriteFile((HANDLE)(LONG_PTR)h, b, n, &r, 0) ? r : HFILE_ERROR; }
LONG WINAPI _llseek(HFILE h, LONG o, int m) { return SetFilePointer((HANDLE)(LONG_PTR)h, o, 0, m); }
void tty_cooked(void);
BOOL WINAPI ReadFile(HANDLE h, LPVOID b, DWORD n, LPDWORD got, LPOVERLAPPED ov) {
    if (got) *got = 0; Obj *o = hget(h, O_FILE); if (!o) return FALSE; gui_flush(); if (o->tu) return tubo_leggi(o, b, n, got, ov);
    i64 r; do r = ov ? sys4(S_PREAD, o->fd, P(b), n, (u64)ov->Offset | (u64)ov->OffsetHigh << 32) : sys3(S_READ, o->fd, P(b), n); while (r == -4);
    if (r == -29) r = sys3(S_READ, o->fd, P(b), n); if (r < 0) FAIL(r == -5 ? ERROR_BROKEN_PIPE : kerr(r), FALSE);
    if (ov) { ov_fine(o, ov, (DWORD)r, !r && n ? ERROR_HANDLE_EOF : 0); if (!r && n) FAIL(ERROR_HANDLE_EOF, FALSE); }
    if (got) *got = (DWORD)r;
    if (!r && n) { KStat s; if (sys2(S_FSTAT, o->fd, P(&s)) >= 0 && (s.mode & 0xF000) == 0x1000) FAIL(ERROR_BROKEN_PIPE, FALSE); } return TRUE;
}
BOOL WINAPI WriteFile(HANDLE h, LPCVOID b, DWORD n, LPDWORD put, LPOVERLAPPED ov) {
    if (put) *put = 0; Obj *o = hget(h, O_FILE); if (!o) return FALSE; if (o->tu) return tubo_scrivi(o, b, n, put, ov); DWORD k = 0; u64 off = ov ? (u64)ov->Offset | (u64)ov->OffsetHigh << 32 : 0;
    if (o->append) sys3(S_LSEEK, o->fd, 0, 2);
    while (k < n) { i64 r = ov && off != ~0ull ? sys4(S_PWRITE, o->fd, P((u8 *)b + k), n - k, off + k) : sys3(S_WRITE, o->fd, P((u8 *)b + k), n - k); if (r == -4 || r == -11) continue; if (r <= 0) FAIL(kerr(r), FALSE); k += (DWORD)r; }
    if (ov) ov_fine(o, ov, k, 0); if (put) *put = k; return TRUE;
}
BOOL WINAPI ReadFileEx(HANDLE h, LPVOID b, DWORD n, LPOVERLAPPED o, LPOVERLAPPED_COMPLETION_ROUTINE c) { DWORD g; BOOL r = ReadFile(h, b, n, &g, o); if (r && c) c(0, g, o); return r; }
BOOL WINAPI WriteFileEx(HANDLE h, LPCVOID b, DWORD n, LPOVERLAPPED o, LPOVERLAPPED_COMPLETION_ROUTINE c) { DWORD g; BOOL r = WriteFile(h, b, n, &g, o); if (r && c) c(0, g, o); return r; }
BOOL WINAPI CancelSynchronousIo(HANDLE h) { return TRUE; }
BOOL WINAPI FlushFileBuffers(HANDLE h) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; sys1(S_FSYNC, o->fd); return TRUE; }
BOOL WINAPI SetFilePointerEx(HANDLE h, LARGE_INTEGER d, PLARGE_INTEGER n, DWORD m) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; i64 r = sys3(S_LSEEK, o->fd, d.QuadPart, m); if (r < 0) FAIL(r == -22 ? ERROR_NEGATIVE_SEEK : kerr(r), FALSE); if (n) n->QuadPart = r; return TRUE; }
DWORD WINAPI SetFilePointer(HANDLE h, LONG lo, PLONG hi, DWORD m) { LARGE_INTEGER d, n; if (hi) { d.LowPart = lo; d.HighPart = *hi; } else d.QuadPart = lo; if (!SetFilePointerEx(h, d, &n, m)) return INVALID_SET_FILE_POINTER; if (hi) *hi = n.HighPart; SetLastError(0); return n.LowPart; }
BOOL WINAPI SetEndOfFile(HANDLE h) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; i64 p = sys3(S_LSEEK, o->fd, 0, 1), r = sys2(S_FTRUNCATE, o->fd, p); if (r < 0) FAIL(kerr(r), FALSE); return TRUE; }
BOOL WINAPI SetFileValidData(HANDLE h, LONGLONG n) { return TRUE; }
BOOL WINAPI GetFileSizeEx(HANDLE h, PLARGE_INTEGER n) { Obj *o = hget(h, O_FILE); KStat s; if (!o) return FALSE; i64 r = sys2(S_FSTAT, o->fd, P(&s)); if (r < 0) FAIL(kerr(r), FALSE); n->QuadPart = s.size; return TRUE; }
DWORD WINAPI GetFileSize(HANDLE h, LPDWORD hi) { LARGE_INTEGER n; if (!GetFileSizeEx(h, &n)) return INVALID_FILE_SIZE; if (hi) *hi = n.HighPart; SetLastError(0); return n.LowPart; }
DWORD WINAPI GetFileType(HANDLE h) { Obj *o = hget(h, O_FILE); KStat s; if (o && o->tu) return FILE_TYPE_PIPE; if (!o || sys2(S_FSTAT, o->fd, P(&s)) < 0) return FILE_TYPE_UNKNOWN; SetLastError(0); switch (s.mode & 0xF000) { case 0x2000: return FILE_TYPE_CHAR; case 0x1000: case 0xC000: return FILE_TYPE_PIPE; } return FILE_TYPE_DISK; }
BOOL WINAPI LockFile(HANDLE h, DWORD a, DWORD b, DWORD c, DWORD d) { return TRUE; }
BOOL WINAPI UnlockFile(HANDLE h, DWORD a, DWORD b, DWORD c, DWORD d) { return TRUE; }
BOOL WINAPI LockFileEx(HANDLE h, DWORD f, DWORD r, DWORD a, DWORD b, LPOVERLAPPED o) { return TRUE; }
BOOL WINAPI UnlockFileEx(HANDLE h, DWORD r, DWORD a, DWORD b, LPOVERLAPPED o) { return TRUE; }
BOOL WINAPI CreatePipe(PHANDLE r, PHANDLE w, LPSECURITY_ATTRIBUTES s, DWORD n) { int p[2]; i64 e = sys2(S_PIPE2, P(p), 0x80000); if (e < 0) FAIL(kerr(e), FALSE); *r = con_file(p[0]); *w = con_file(p[1]); return TRUE; }
BOOL WINAPI DeviceIoControl(HANDLE h, DWORD c, LPVOID i, DWORD ni, LPVOID o, DWORD no, LPDWORD r, LPOVERLAPPED ov) { FAIL(ERROR_INVALID_FUNCTION, FALSE); }
static u64 ft(u64 s, u64 n) { return (s + 11644473600ull) * 10000000ull + n / 100; }
static DWORD attr(KStat *s, const char *name) { DWORD a = (s->mode & 0xF000) == 0x4000 ? FILE_ATTRIBUTE_DIRECTORY : FILE_ATTRIBUTE_ARCHIVE; if (!(s->mode & 0222)) a |= FILE_ATTRIBUTE_READONLY; if (name && name[0] == '.' && name[1] && name[1] != '.') a |= FILE_ATTRIBUTE_HIDDEN; return a; }
DWORD WINAPI GetFileAttributesW(LPCWSTR n) { char *u = upath(n); KStat s; i64 r = u ? kstat(u, &s) : -2; DWORD a = r < 0 ? 0 : attr(&s, strrchr(u, '/') ? strrchr(u, '/') + 1 : 0); xfree(u); if (r < 0) FAIL(r == -2 ? ERROR_FILE_NOT_FOUND : kerr(r), INVALID_FILE_ATTRIBUTES); return a; }
DWORD WINAPI GetFileAttributesA(LPCSTR n) AW1(DWORD, n, GetFileAttributesW(w))
BOOL WINAPI SetFileAttributesW(LPCWSTR n, DWORD a) { char *u = upath(n); KStat s; if (!u || kstat(u, &s) < 0) { xfree(u); FAIL(ERROR_FILE_NOT_FOUND, FALSE); } sys2(S_CHMOD, P(u), a & 1 ? s.mode & 0555 : (s.mode & 0777) | 0200); xfree(u); return TRUE; }
BOOL WINAPI SetFileAttributesA(LPCSTR n, DWORD a) AW1(BOOL, n, SetFileAttributesW(w, a))
BOOL WINAPI GetFileAttributesExW(LPCWSTR n, GET_FILEEX_INFO_LEVELS l, LPVOID o) { char *u = upath(n); KStat s; i64 r = u ? kstat(u, &s) : -2; WIN32_FILE_ATTRIBUTE_DATA *d = o; if (r < 0) { xfree(u); FAIL(ERROR_FILE_NOT_FOUND, FALSE); } d->dwFileAttributes = attr(&s, 0); xfree(u); *(u64 *)&d->ftCreationTime = *(u64 *)&d->ftLastWriteTime = ft(s.mt, s.mtn); *(u64 *)&d->ftLastAccessTime = ft(s.at, s.atn); d->nFileSizeHigh = s.size >> 32; d->nFileSizeLow = (DWORD)s.size; return TRUE; }
BOOL WINAPI GetFileAttributesExA(LPCSTR n, GET_FILEEX_INFO_LEVELS l, LPVOID o) AW1(BOOL, n, GetFileAttributesExW(w, l, o))
BOOL WINAPI GetFileInformationByHandle(HANDLE h, LPBY_HANDLE_FILE_INFORMATION i) { Obj *o = hget(h, O_FILE); KStat s; if (!o) return FALSE; i64 r = sys2(S_FSTAT, o->fd, P(&s)); if (r < 0) FAIL(kerr(r), FALSE); memset(i, 0, sizeof *i); i->dwFileAttributes = attr(&s, 0); *(u64 *)&i->ftCreationTime = *(u64 *)&i->ftLastWriteTime = ft(s.mt, s.mtn); *(u64 *)&i->ftLastAccessTime = ft(s.at, s.atn); i->dwVolumeSerialNumber = (DWORD)s.dev + 1; i->nFileSizeHigh = s.size >> 32; i->nFileSizeLow = (DWORD)s.size; i->nNumberOfLinks = (DWORD)s.nlink; i->nFileIndexHigh = s.ino >> 32; i->nFileIndexLow = (DWORD)s.ino; return TRUE; }
BOOL WINAPI GetFileInformationByHandleEx(HANDLE h, FILE_INFO_BY_HANDLE_CLASS c, LPVOID o, DWORD n) {
    BY_HANDLE_FILE_INFORMATION i; if (!GetFileInformationByHandle(h, &i)) return FALSE; if (c == 0) { FILE_BASIC_INFO *b = o; memset(b, 0, sizeof *b); b->FileAttributes = i.dwFileAttributes; b->CreationTime.QuadPart = b->LastWriteTime.QuadPart = b->ChangeTime.QuadPart = *(i64 *)&i.ftLastWriteTime; b->LastAccessTime.QuadPart = *(i64 *)&i.ftLastAccessTime; return TRUE; }
    if (c == 1) { FILE_STANDARD_INFO *b = o; memset(b, 0, sizeof *b); b->EndOfFile.QuadPart = b->AllocationSize.QuadPart = (u64)i.nFileSizeHigh << 32 | i.nFileSizeLow; b->NumberOfLinks = 1; b->Directory = !!(i.dwFileAttributes & 16); return TRUE; } if (c == 9) { ((DWORD *)o)[0] = i.dwFileAttributes; ((DWORD *)o)[1] = 0; return TRUE; }
    if (c == 18) { memset(o, 0, 24); *(u64 *)o = i.dwVolumeSerialNumber; ((u64 *)o)[1] = (u64)i.nFileIndexHigh << 32 | i.nFileIndexLow; return TRUE; } FAIL(ERROR_INVALID_PARAMETER, FALSE);
}
BOOL WINAPI SetFileInformationByHandle(HANDLE h, FILE_INFO_BY_HANDLE_CLASS c, LPVOID i, DWORD n) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; if (c == 6) { sys2(S_FTRUNCATE, o->fd, *(u64 *)i); return TRUE; } if (c == 4) { o->del = *(BYTE *)i; return TRUE; } if (c == 0 || c == 5) return TRUE; FAIL(ERROR_INVALID_PARAMETER, FALSE); }
BOOL WINAPI GetFileTime(HANDLE h, LPFILETIME c, LPFILETIME a, LPFILETIME w) { BY_HANDLE_FILE_INFORMATION i; if (!GetFileInformationByHandle(h, &i)) return FALSE; if (c) *c = i.ftCreationTime; if (a) *a = i.ftLastAccessTime; if (w) *w = i.ftLastWriteTime; return TRUE; }
BOOL WINAPI SetFileTime(HANDLE h, const FILETIME *c, const FILETIME *a, const FILETIME *w) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; const FILETIME *f[2] = { a, w }; u64 t[4]; for (int i = 0; i < 2; i++) { if (f[i]) { u64 v = *(u64 *)f[i]; t[i * 2] = v / 10000000 - 11644473600ull; t[i * 2 + 1] = v % 10000000 * 100; } else { t[i * 2] = 0; t[i * 2 + 1] = 0x3ffffffe; } } sys4(S_UTIMENSAT, o->fd, 0, P(t), 0); return TRUE; }
BOOL WINAPI DeleteFileW(LPCWSTR n) { char *u = upath(n); KStat s; if (u && kstat(u, &s) >= 0 && (s.mode & 0xF000) == 0x4000) { xfree(u); FAIL(ERROR_ACCESS_DENIED, FALSE); } i64 r = u ? sys1(S_UNLINK, P(u)) : -2; xfree(u); if (r < 0) FAIL(kerr(r), FALSE); return TRUE; }
BOOL WINAPI DeleteFileA(LPCSTR n) AW1(BOOL, n, DeleteFileW(w))
BOOL WINAPI CreateDirectoryW(LPCWSTR n, LPSECURITY_ATTRIBUTES a) { char *u = upath(n); i64 r = u ? sys2(S_MKDIR, P(u), 0755) : -20; xfree(u); if (r < 0) FAIL(r == -2 ? ERROR_PATH_NOT_FOUND : kerr(r), FALSE); return TRUE; }
BOOL WINAPI CreateDirectoryA(LPCSTR n, LPSECURITY_ATTRIBUTES a) AW1(BOOL, n, CreateDirectoryW(w, a))
BOOL WINAPI CreateDirectoryExW(LPCWSTR t, LPCWSTR n, LPSECURITY_ATTRIBUTES a) { return CreateDirectoryW(n, a); }
BOOL WINAPI RemoveDirectoryW(LPCWSTR n) { char *u = upath(n); i64 r = u ? sys1(S_RMDIR, P(u)) : -20; xfree(u); if (r < 0) FAIL(kerr(r), FALSE); return TRUE; }
BOOL WINAPI RemoveDirectoryA(LPCSTR n) AW1(BOOL, n, RemoveDirectoryW(w))
BOOL WINAPI CopyFileW(LPCWSTR a, LPCWSTR b, BOOL fail) {
    HANDLE s = CreateFileW(a, GENERIC_READ, 3, 0, OPEN_EXISTING, 0, 0); if (s == INVALID_HANDLE_VALUE) return FALSE; HANDLE d = CreateFileW(b, GENERIC_WRITE, 0, 0, fail ? CREATE_NEW : CREATE_ALWAYS, 0, 0); if (d == INVALID_HANDLE_VALUE) { DWORD e = GetLastError(); CloseHandle(s); FAIL(e, FALSE); }
    char *t = xmalloc(65536); DWORD n, m; BOOL ok = TRUE; while (ReadFile(s, t, 65536, &n, 0) && n) if (!WriteFile(d, t, n, &m, 0)) { ok = FALSE; break; } FILETIME f; GetFileTime(s, 0, 0, &f); SetFileTime(d, 0, 0, &f); xfree(t); CloseHandle(s); CloseHandle(d); return ok;
}
BOOL WINAPI CopyFileA(LPCSTR a, LPCSTR b, BOOL f) { WCHAR *x = A2W(a), *y = A2W(b); BOOL r = CopyFileW(x, y, f); xfree(x); xfree(y); return r; }
BOOL WINAPI CopyFileExW(LPCWSTR a, LPCWSTR b, LPPROGRESS_ROUTINE p, LPVOID d, LPBOOL c, DWORD f) { return CopyFileW(a, b, f & COPY_FILE_FAIL_IF_EXISTS); }
BOOL WINAPI MoveFileExW(LPCWSTR a, LPCWSTR b, DWORD f) { if (!b) return f & MOVEFILE_DELAY_UNTIL_REBOOT ? TRUE : DeleteFileW(a); char *x = upath(a), *y = upath(b); KStat s; i64 r; if (!x || !y) r = -2; else if (!(f & MOVEFILE_REPLACE_EXISTING) && kstat(y, &s) >= 0 && uicmp(x, y)) r = -17; else r = sys2(S_RENAME, P(x), P(y)); xfree(x); xfree(y); if (r == -18) { if (CopyFileW(a, b, !(f & 1))) return DeleteFileW(a); return FALSE; } if (r < 0) FAIL(kerr(r), FALSE); return TRUE; }
BOOL WINAPI MoveFileExA(LPCSTR a, LPCSTR b, DWORD f) { WCHAR *x = A2W(a), *y = b ? A2W(b) : 0; BOOL r = MoveFileExW(x, y, f); DWORD e = GetLastError(); xfree(x); xfree(y); SetLastError(e); return r; }
BOOL WINAPI MoveFileW(LPCWSTR a, LPCWSTR b) { return MoveFileExW(a, b, MOVEFILE_COPY_ALLOWED); }
BOOL WINAPI MoveFileA(LPCSTR a, LPCSTR b) { return MoveFileExA(a, b, MOVEFILE_COPY_ALLOWED); }
BOOL WINAPI MoveFileWithProgressW(LPCWSTR a, LPCWSTR b, LPPROGRESS_ROUTINE p, LPVOID d, DWORD f) { return MoveFileExW(a, b, f); }
BOOL WINAPI ReplaceFileW(LPCWSTR a, LPCWSTR b, LPCWSTR bk, DWORD f, LPVOID x, LPVOID y) { if (bk) CopyFileW(a, bk, FALSE); return MoveFileExW(b, a, MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED); }
BOOL WINAPI CreateHardLinkW(LPCWSTR n, LPCWSTR o, LPSECURITY_ATTRIBUTES a) { return CopyFileW(o, n, TRUE); }
BOOL WINAPI CreateHardLinkA(LPCSTR n, LPCSTR o, LPSECURITY_ATTRIBUTES a) { return CopyFileA(o, n, TRUE); }
BOOLEAN WINAPI CreateSymbolicLinkW(LPCWSTR n, LPCWSTR o, DWORD f) { FAIL(ERROR_NOT_SUPPORTED, FALSE); }

static int wild(const WCHAR *p, const WCHAR *s) { for (; *p; p++) { if (*p == '*') { while (*p == '*') p++; if (!*p || (*p == '.' && p[1] == '*' && !p[2])) return 1; for (;; s++) { if (wild(p, s)) return 1; if (!*s) return 0; } } if (*p == '?') { if (*s) s++; } else { if (lowW(*p) != lowW(*s)) return *p == '.' && !*s && !p[1]; s++; } } return !*s; }
BOOL WINAPI PathMatchSpecW(LPCWSTR s, LPCWSTR p) { while (*p) { WCHAR t[260]; int n = 0; while (*p == ' ') p++; while (*p && *p != ';') { if (n < 259) t[n++] = *p; p++; } t[n] = 0; if (wild(t, s)) return TRUE; if (*p) p++; } return FALSE; }
BOOL WINAPI PathMatchSpecA(LPCSTR s, LPCSTR p) { WCHAR *a = A2W(s), *b = A2W(p); BOOL r = PathMatchSpecW(a, b); xfree(a); xfree(b); return r; }
typedef struct { int n, i; WIN32_FIND_DATAW *d; } Find;
static int fdcmp(WIN32_FIND_DATAW *a, WIN32_FIND_DATAW *b) { return _wcsicmp(a->cFileName, b->cFileName); }
HANDLE WINAPI FindFirstFileExW(LPCWSTR n, FINDEX_INFO_LEVELS l, LPVOID out, FINDEX_SEARCH_OPS so, LPVOID sf, DWORD fl) {
    WCHAR *f = fullpath(n); int k = wcslen(f); if (!k || f[k - 1] == '\\') { xfree(f); FAIL(ERROR_FILE_NOT_FOUND, INVALID_HANDLE_VALUE); }
    WCHAR *sl = wcsrchr(f, '\\'); WCHAR pat[260]; lstrcpynW(pat, sl + 1, 260); sl[1] = 0; char *u = upath(f); xfree(f);
    i64 fd = u ? sys3(S_OPEN, P(u), 0x90000, 0) : -2; if (fd < 0) { xfree(u); FAIL(ERROR_PATH_NOT_FOUND, INVALID_HANDLE_VALUE); }
    char *b = xmalloc(32768); i64 g; Find *r = xalloc(sizeof *r); int cap = 0;
    while ((g = sys3(S_GETDENTS64, fd, P(b), 32768)) > 0) for (i64 o = 0; o < g;) {
        Dent *d = (Dent *)(b + o); o += d->len; WCHAR *w = U2W(d->name);
        if (wild(pat, w) && wcslen(w) < 260) {
            if (r->n == cap) { cap = cap ? cap * 2 : 16; r->d = xrealloc(r->d, cap * sizeof *r->d); }
            WIN32_FIND_DATAW *x = &r->d[r->n]; memset(x, 0, sizeof *x); char *q = xmalloc(strlen(u) + strlen(d->name) + 2); strcpy(q, u); strcat(q, "/"); strcat(q, d->name); KStat s;
            if (kstat(q, &s) >= 0) { x->dwFileAttributes = attr(&s, d->name); *(u64 *)&x->ftCreationTime = *(u64 *)&x->ftLastWriteTime = *(u64 *)&x->ftLastAccessTime = ft(s.mt, s.mtn); if (!(x->dwFileAttributes & 16)) { x->nFileSizeLow = (DWORD)s.size; x->nFileSizeHigh = s.size >> 32; } wcscpy(x->cFileName, w); r->n++; } xfree(q);
        } xfree(w);
    }
    sys1(S_CLOSE, fd); xfree(b); xfree(u);
    if (!r->n) { xfree(r->d); xfree(r); FAIL(ERROR_FILE_NOT_FOUND, INVALID_HANDLE_VALUE); }
    qsort(r->d, r->n, sizeof *r->d, (void *)fdcmp); *(WIN32_FIND_DATAW *)out = r->d[0]; r->i = 1; Obj *o = onew(O_FIND); o->data = r; return hnew(o);
}
HANDLE WINAPI FindFirstFileW(LPCWSTR n, LPWIN32_FIND_DATAW d) { return FindFirstFileExW(n, 0, d, 0, 0, 0); }
BOOL WINAPI FindNextFileW(HANDLE h, LPWIN32_FIND_DATAW d) { Obj *o = hget(h, O_FIND); if (!o) return FALSE; Find *r = o->data; if (r->i >= r->n) FAIL(ERROR_NO_MORE_FILES, FALSE); *d = r->d[r->i++]; return TRUE; }
BOOL WINAPI FindClose(HANDLE h) { Obj *o = hget(h, O_FIND); if (!o) return FALSE; xfree(((Find *)o->data)->d); return CloseHandle(h); }
static void fdA(WIN32_FIND_DATAW *w, WIN32_FIND_DATAA *a) { memcpy(a, w, FIELD_OFFSET(WIN32_FIND_DATAW, cFileName)); outA(w->cFileName, a->cFileName, 260); outA(w->cAlternateFileName, a->cAlternateFileName, 14); }
HANDLE WINAPI FindFirstFileA(LPCSTR n, LPWIN32_FIND_DATAA d) { WCHAR *w = A2W(n); WIN32_FIND_DATAW x; HANDLE h = FindFirstFileW(w, &x); xfree(w); if (h != INVALID_HANDLE_VALUE) fdA(&x, d); return h; }
HANDLE WINAPI FindFirstFileExA(LPCSTR n, FINDEX_INFO_LEVELS l, LPVOID d, FINDEX_SEARCH_OPS so, LPVOID sf, DWORD fl) { return FindFirstFileA(n, d); }
BOOL WINAPI FindNextFileA(HANDLE h, LPWIN32_FIND_DATAA d) { WIN32_FIND_DATAW x; if (!FindNextFileW(h, &x)) return FALSE; fdA(&x, d); return TRUE; }
HANDLE WINAPI FindFirstStreamW(LPCWSTR n, STREAM_INFO_LEVELS l, LPVOID d, DWORD f) { FAIL(ERROR_HANDLE_EOF, INVALID_HANDLE_VALUE); }
BOOL WINAPI FindNextStreamW(HANDLE h, LPVOID d) { FAIL(ERROR_HANDLE_EOF, FALSE); }
// Avviso di cartella cambiata: si confronta un'impronta di nomi, date e misure, al massimo due volte al secondo.
static u64 impronta(const char *dir) {
    i64 fd = sys3(S_OPEN, P(dir), 0x90000, 0), g; if (fd < 0) return 1; char *b = xmalloc(32768), *q = xmalloc(strlen(dir) + 300); u64 h = 0; int visti = 0;
    while ((g = sys3(S_GETDENTS64, fd, P(b), 32768)) > 0) for (i64 o = 0; o < g;) {
        Dent *d = (Dent *)(b + o); o += d->len; if (!strcmp(d->name, ".") || !strcmp(d->name, "..")) continue; u64 x = 5381; for (char *c = d->name; *c; c++) x = x * 33 + (u8)*c;
        KStat s; if (visti++ < 500) { strcpy(q, dir); strcat(q, "/"); strcat(q, d->name); if (kstat(q, &s) >= 0) x = (x ^ s.size) * 1099511628211ull ^ s.mt * 31 ^ s.mtn; } h += x * 1099511628211ull;
    }
    xfree(b); xfree(q); sys1(S_CLOSE, fd); return h;
}
int cartella_cambiata(Obj *o) { u64 t = now_ns(); if (!o->on && t - (u64)o->max * 1000000ull > 500000000ull) { u64 h = impronta(o->data); if (h != o->size) { o->size = h; o->on = 1; } o->max = (int)(now_ns() / 1000000); } return o->on; }
HANDLE WINAPI FindFirstChangeNotificationW(LPCWSTR n, BOOL s, DWORD f) { char *u = upath(n); KStat k; if (!u || kstat(u, &k) < 0) { xfree(u); FAIL(ERROR_FILE_NOT_FOUND, INVALID_HANDLE_VALUE); } Obj *o = onew(O_CARTELLA); o->data = u; o->size = impronta(u); o->max = (int)(now_ns() / 1000000); return hnew(o); }
HANDLE WINAPI FindFirstChangeNotificationA(LPCSTR n, BOOL s, DWORD f) { WCHAR *w = A2W(n); HANDLE h = FindFirstChangeNotificationW(w, s, f); xfree(w); return h; }
BOOL WINAPI FindNextChangeNotification(HANDLE h) { Obj *o = hget(h, O_CARTELLA); if (!o) return FALSE; o->on = 0; return TRUE; }
BOOL WINAPI FindCloseChangeNotification(HANDLE h) { return CloseHandle(h); }
BOOL WINAPI ReadDirectoryChangesW(HANDLE h, LPVOID b, DWORD n, BOOL s, DWORD f, LPDWORD r, LPOVERLAPPED o, LPOVERLAPPED_COMPLETION_ROUTINE c) { FAIL(ERROR_NOT_SUPPORTED, FALSE); }

// Copia una stringa con le regole di Windows: caratteri scritti, o spazio necessario.
static DWORD outs(const WCHAR *s, LPWSTR o, DWORD n) { DWORD l = wcslen(s); if (l + 1 > n) return l + 1; wcscpy(o, s); return l; }
static DWORD outsA(const WCHAR *s, LPSTR o, DWORD n) { char *a = W2A(s); DWORD l = strlen(a); if (l + 1 > n) l++; else strcpy(o, a); xfree(a); return l; }
DWORD WINAPI GetFullPathNameW(LPCWSTR n, DWORD c, LPWSTR o, LPWSTR *fp) { if (!n || !*n) FAIL(ERROR_INVALID_NAME, 0); WCHAR *f = fullpath(n); DWORD r = outs(f, o, c); xfree(f); if (fp) { *fp = 0; if (r < c) { WCHAR *s = wcsrchr(o, '\\'); if (s && s[1]) *fp = s + 1; } } return r; }
DWORD WINAPI GetFullPathNameA(LPCSTR n, DWORD c, LPSTR o, LPSTR *fp) { WCHAR *w = A2W(n), *f = fullpath(w); DWORD r = outsA(f, o, c); xfree(f); xfree(w); if (fp) { *fp = 0; if (r < c) { char *s = strrchr(o, '\\'); if (s && s[1]) *fp = s + 1; } } return r; }
DWORD WINAPI GetLongPathNameW(LPCWSTR n, LPWSTR o, DWORD c) { if (GetFileAttributesW(n) == INVALID_FILE_ATTRIBUTES) return 0; return outs(n, o, c); }
DWORD WINAPI GetShortPathNameW(LPCWSTR n, LPWSTR o, DWORD c) { return GetLongPathNameW(n, o, c); }
DWORD WINAPI GetLongPathNameA(LPCSTR n, LPSTR o, DWORD c) AW1(DWORD, n, outsA(w, o, c))
DWORD WINAPI GetShortPathNameA(LPCSTR n, LPSTR o, DWORD c) AW1(DWORD, n, outsA(w, o, c))
DWORD WINAPI GetFinalPathNameByHandleW(HANDLE h, LPWSTR o, DWORD c, DWORD f) { Obj *x = hget(h, O_FILE); if (!x || !x->name) return 0; WCHAR *t = xmalloc((wcslen(x->name) + 5) * 2); wcscpy(t, L"\\\\?\\"); wcscat(t, x->name); DWORD r = outs(t, o, c); xfree(t); return r; }
DWORD WINAPI GetCurrentDirectoryW(DWORD n, LPWSTR o) { return outs(cwd, o, n); }
DWORD WINAPI GetCurrentDirectoryA(DWORD n, LPSTR o) { return outsA(cwd, o, n); }
BOOL WINAPI SetCurrentDirectoryW(LPCWSTR n) { WCHAR *f = fullpath(n); char *u = upath(f); i64 r = u ? sys1(S_CHDIR, P(u)) : -2; xfree(u); if (r < 0) { xfree(f); FAIL(r == -2 ? ERROR_PATH_NOT_FOUND : kerr(r), FALSE); } int k = wcslen(f); if (k > 3 && f[k - 1] == '\\') f[k - 1] = 0; cwd = f; return TRUE; }
BOOL WINAPI SetCurrentDirectoryA(LPCSTR n) AW1(BOOL, n, SetCurrentDirectoryW(w))
#define DIRF(name, s) UINT WINAPI name##W(LPWSTR o, UINT n) { return outs(s, o, n); } UINT WINAPI name##A(LPSTR o, UINT n) { return outsA(s, o, n); }
DIRF(GetWindowsDirectory, L"C:\\Windows") DIRF(GetSystemWindowsDirectory, L"C:\\Windows") DIRF(GetSystemDirectory, L"C:\\Windows\\System32") DIRF(GetSystemWow64Directory, L"C:\\Windows\\System32")
DWORD WINAPI GetTempPathW(DWORD n, LPWSTR o) { return outs(L"C:\\Users\\utente\\AppData\\Local\\Temp\\", o, n); }
DWORD WINAPI GetTempPathA(DWORD n, LPSTR o) { return outsA(L"C:\\Users\\utente\\AppData\\Local\\Temp\\", o, n); }
DWORD WINAPI GetTempPath2W(DWORD n, LPWSTR o) { return GetTempPathW(n, o); }
UINT WINAPI GetTempFileNameW(LPCWSTR d, LPCWSTR p, UINT u, LPWSTR o) { WCHAR pre[4] = { 0 }; if (p) lstrcpynW(pre, p, 4); UINT i = u ? u : (UINT)(now_ns() >> 10) & 0xFFFF; int k = wcslen(d); for (int t = 0; t < 65536; t++, i = (i + 1) & 0xFFFF) { if (!i) i = 1; sfW(o, 260, L"%s%s%s%X.tmp", d, k && d[k - 1] == '\\' ? L"" : L"\\", pre, i); if (u) return u; HANDLE h = CreateFileW(o, GENERIC_WRITE, 0, 0, CREATE_NEW, 0, 0); if (h != INVALID_HANDLE_VALUE) { CloseHandle(h); return i; } if (GetLastError() != ERROR_FILE_EXISTS) return 0; } return 0; }
UINT WINAPI GetTempFileNameA(LPCSTR d, LPCSTR p, UINT u, LPSTR o) { WCHAR *a = A2W(d), *b = p ? A2W(p) : 0, t[300]; UINT r = GetTempFileNameW(a, b, u, t); if (r) outA(t, o, 260); xfree(a); xfree(b); return r; }
DWORD WINAPI SearchPathW(LPCWSTR p, LPCWSTR n, LPCWSTR e, DWORD c, LPWSTR o, LPWSTR *fp) {
    WCHAR *path = p ? wdup(p) : 0; if (!p) { WCHAR *ed = exe_dir(), *t = xmalloc(65536); wcscpy(t, ed); wcscat(t, L";.;C:\\Windows\\System32;C:\\Windows;"); GetEnvironmentVariableW(L"PATH", t + wcslen(t), 30000); path = t; xfree(ed); }
    for (WCHAR *q = path; *q;) { WCHAR *z = q; while (*z && *z != ';') z++; WCHAR sv = *z; *z = 0; for (int k = 0; k < 2; k++) { if (k && !e) break; WCHAR *f = xmalloc((wcslen(q) + wcslen(n) + (e ? wcslen(e) : 0) + 3) * 2); wcscpy(f, q); wcscat(f, L"\\"); wcscat(f, n); if (k) wcscat(f, e); DWORD a = GetFileAttributesW(f); if (a != INVALID_FILE_ATTRIBUTES && !(a & 16)) { DWORD r = GetFullPathNameW(f, c, o, fp); xfree(f); xfree(path); return r; } xfree(f); } *z = sv; q = sv ? z + 1 : z; }
    xfree(path); FAIL(ERROR_FILE_NOT_FOUND, 0);
}
DWORD WINAPI SearchPathA(LPCSTR p, LPCSTR n, LPCSTR e, DWORD c, LPSTR o, LPSTR *fp) { WCHAR *a = p ? A2W(p) : 0, *b = A2W(n), *x = e ? A2W(e) : 0, t[1024]; DWORD r = SearchPathW(a, b, x, 1024, t, 0); xfree(a); xfree(b); xfree(x); if (!r) return 0; r = outsA(t, o, c); if (fp && r < c) { char *s = strrchr(o, '\\'); *fp = s ? s + 1 : 0; } return r; }
WCHAR *exe_dir(void);
DWORD WINAPI GetLogicalDrives(void) { return 1 << 2 | 1 << 3 | 1 << 25; }
DWORD WINAPI GetLogicalDriveStringsW(DWORD n, LPWSTR o) { if (n < 13) return 13; memcpy(o, L"C:\\\0D:\\\0Z:\\\0", 26); return 12; }
DWORD WINAPI GetLogicalDriveStringsA(DWORD n, LPSTR o) { if (n < 13) return 13; memcpy(o, "C:\\\0D:\\\0Z:\\\0", 13); return 12; }
UINT WINAPI GetDriveTypeW(LPCWSTR r) { if (!r) return DRIVE_FIXED; WCHAR c = upW(r[0]); return c == 'C' || c == 'D' || c == 'Z' ? DRIVE_FIXED : r[0] == '\\' ? DRIVE_REMOTE : DRIVE_NO_ROOT_DIR; }
UINT WINAPI GetDriveTypeA(LPCSTR r) { WCHAR w[2] = { r ? (u8)r[0] : 'C', 0 }; return GetDriveTypeW(w); }
BOOL WINAPI GetVolumeInformationW(LPCWSTR r, LPWSTR n, DWORD nn, LPDWORD ser, LPDWORD mx, LPDWORD fl, LPWSTR fs, DWORD fn) { WCHAR c = r ? upW(*r) : 'C'; if (n && nn) lstrcpynW(n, c == 'D' ? L"DATI" : L"SISTEMA", nn); if (ser) *ser = 0x05B0000 + c; if (mx) *mx = 255; if (fl) *fl = FILE_CASE_PRESERVED_NAMES | FILE_UNICODE_ON_DISK; if (fs && fn) lstrcpynW(fs, c == 'D' ? L"exFAT" : L"NTFS", fn); return TRUE; }
BOOL WINAPI GetVolumeInformationA(LPCSTR r, LPSTR n, DWORD nn, LPDWORD ser, LPDWORD mx, LPDWORD fl, LPSTR fs, DWORD fn) { WCHAR a[2] = { r ? (u8)*r : 'C', 0 }, x[64], y[64]; GetVolumeInformationW(a, x, 64, ser, mx, fl, y, 64); if (n) outA(x, n, nn); if (fs) outA(y, fs, fn); return TRUE; }
BOOL WINAPI GetVolumePathNameW(LPCWSTR n, LPWSTR o, DWORD c) { WCHAR *f = fullpath(n); if (c > 3) { o[0] = f[0]; o[1] = ':'; o[2] = '\\'; o[3] = 0; } xfree(f); return TRUE; }
DWORD WINAPI QueryDosDeviceW(LPCWSTR n, LPWSTR o, DWORD c) { FAIL(ERROR_FILE_NOT_FOUND, 0); }
BOOL WINAPI GetDiskFreeSpaceExW(LPCWSTR r, PULARGE_INTEGER a, PULARGE_INTEGER t, PULARGE_INTEGER f) { char *u = upath(r ? r : L"."); u64 s[16]; i64 k = u ? sys2(S_STATFS, P(u), P(s)) : -2; xfree(u); if (k < 0) FAIL(ERROR_PATH_NOT_FOUND, FALSE); if (a) a->QuadPart = s[4] * s[1]; if (t) t->QuadPart = s[2] * s[1]; if (f) f->QuadPart = s[3] * s[1]; return TRUE; }
BOOL WINAPI GetDiskFreeSpaceExA(LPCSTR r, PULARGE_INTEGER a, PULARGE_INTEGER t, PULARGE_INTEGER f) { WCHAR *w = r ? A2W(r) : 0; BOOL k = GetDiskFreeSpaceExW(w, a, t, f); xfree(w); return k; }
BOOL WINAPI GetDiskFreeSpaceW(LPCWSTR r, LPDWORD spc, LPDWORD bps, LPDWORD fc, LPDWORD tc) { ULARGE_INTEGER a, t, f; if (!GetDiskFreeSpaceExW(r, &a, &t, &f)) return FALSE; if (spc) *spc = 8; if (bps) *bps = 512; if (fc) *fc = (DWORD)MINI(f.QuadPart / 4096, 0x7fffffffull); if (tc) *tc = (DWORD)MINI(t.QuadPart / 4096, 0x7fffffffull); return TRUE; }
BOOL WINAPI GetDiskFreeSpaceA(LPCSTR r, LPDWORD spc, LPDWORD bps, LPDWORD fc, LPDWORD tc) { WCHAR *w = r ? A2W(r) : 0; BOOL k = GetDiskFreeSpaceW(w, spc, bps, fc, tc); xfree(w); return k; }
BOOL WINAPI AreFileApisANSI(void) { return TRUE; }
void WINAPI SetFileApisToOEM(void) {}
void WINAPI SetFileApisToANSI(void) {}
UINT WINAPI SetErrorMode(UINT m) { return 0; }
UINT WINAPI GetErrorMode(void) { return 0; }
BOOL WINAPI SetThreadErrorMode(DWORD m, LPDWORD o) { if (o) *o = 0; return TRUE; }
BOOL WINAPI SetFileCompletionNotificationModes(HANDLE h, UCHAR f) { return TRUE; }

// Mappature di file: si leggono in memoria condivisa del kernel.
HANDLE WINAPI CreateFileMappingW(HANDLE f, LPSECURITY_ATTRIBUTES a, DWORD p, DWORD hi, DWORD lo, LPCWSTR n) { if (n && !*n) n = 0;
    u64 sz = (u64)hi << 32 | lo; Obj *o = onew(O_MAP); o->prot = p & 0xFF; o->name = n ? wdup(n) : 0;
    if (f == INVALID_HANDLE_VALUE && n) { o->size = sz; int r = sh_apri(o, n, 1); if (r > 0 && o->fd >= 0) { HANDLE h = hnew(o); SetLastError(r == 1 ? ERROR_ALREADY_EXISTS : 0); return h; } }
    if (f == INVALID_HANDLE_VALUE) { o->fd = (int)sys2(S_MEMFD, P("osu"), 1); sys2(S_FTRUNCATE, o->fd, sz); }
    else { Obj *x = hget(f, O_FILE); if (!x) return 0; KStat s; sys2(S_FSTAT, x->fd, P(&s)); if (!sz) sz = s.size; if (!sz) { xfree(o); FAIL(ERROR_FILE_INVALID, 0); } if (sz > s.size) sys2(S_FTRUNCATE, x->fd, sz); o->fd = (int)sys1(S_DUP, x->fd); }
    o->size = sz; SetLastError(0); return hnew(o);
}
HANDLE WINAPI CreateFileMappingA(HANDLE f, LPSECURITY_ATTRIBUTES a, DWORD p, DWORD hi, DWORD lo, LPCSTR n) { WCHAR *w = n ? A2W(n) : 0; HANDLE h = CreateFileMappingW(f, a, p, hi, lo, w); xfree(w); return h; }
HANDLE WINAPI OpenFileMappingW(DWORD a, BOOL i, LPCWSTR n) { if (n) { Obj *o = onew(O_MAP); o->prot = PAGE_READWRITE; o->name = wdup(n); if (sh_apri(o, n, 0) > 0 && o->fd >= 0) return hnew(o); xfree(o->name); xfree(o); } FAIL(ERROR_FILE_NOT_FOUND, 0); }
HANDLE WINAPI OpenFileMappingA(DWORD a, BOOL i, LPCSTR n) { WCHAR *w = n ? A2W(n) : 0; HANDLE h = OpenFileMappingW(a, i, w); xfree(w); return h; }
typedef struct View { struct View *next; void *p; u64 n; } View; static View *views;
LPVOID WINAPI MapViewOfFileEx(HANDLE h, DWORD acc, DWORD hi, DWORD lo, SIZE_T n, LPVOID at) {
    Obj *o = hget(h, O_MAP); if (!o) return 0; u64 off = (u64)hi << 32 | lo; if (!n) n = (SIZE_T)(o->size - off); int cow = acc & FILE_MAP_COPY && !(acc & FILE_MAP_WRITE), wr = acc & (FILE_MAP_WRITE | FILE_MAP_COPY) && (o->prot != PAGE_READONLY || cow); if ((o->prot & 0xEE) == PAGE_WRITECOPY) cow = 1;
    i64 r = sc(S_MMAP, P(at), n, 1 | (wr ? 2 : 0) | (acc & FILE_MAP_EXECUTE ? 4 : 0), (cow ? 2 : 1) | (RVA64 ? 0 : 0x40), o->fd, off); if (r < 0 && r > -4096) FAIL(kerr(r), 0); View *v = xmalloc(sizeof *v); v->p = (void *)(uintptr_t)r; v->n = n; lock(&cl); v->next = views; views = v; unlock(&cl); return v->p;
}
LPVOID WINAPI MapViewOfFile(HANDLE h, DWORD a, DWORD hi, DWORD lo, SIZE_T n) { return MapViewOfFileEx(h, a, hi, lo, n, 0); }
BOOL WINAPI UnmapViewOfFile(LPCVOID p) { lock(&cl); for (View **q = &views; *q; q = &(*q)->next) if ((*q)->p == p) { View *v = *q; *q = v->next; unlock(&cl); sys2(S_MUNMAP, P(p), v->n); xfree(v); return TRUE; } unlock(&cl); FAIL(ERROR_INVALID_ADDRESS, FALSE); }
BOOL WINAPI FlushViewOfFile(LPCVOID p, SIZE_T n) { return TRUE; }

// ---------------- ambiente ----------------
typedef struct { WCHAR *k, *v; } Ev; static Ev *evs; static int nev; static Lock el;
static void eset(const WCHAR *k, const WCHAR *v) {
    lock(&el); int i; for (i = 0; i < nev; i++) if (!_wcsicmp(evs[i].k, k)) break;
    if (!v) { if (i < nev) { xfree(evs[i].k); xfree(evs[i].v); evs[i] = evs[--nev]; } } else if (i < nev) { WCHAR *t = wdup(v); xfree(evs[i].v); evs[i].v = t; } else { evs = xrealloc(evs, (nev + 1) * sizeof *evs); evs[nev].k = wdup(k); evs[nev++].v = wdup(v); } unlock(&el);
}
static const char *const hide[] = { "PATH", "HOME", "SHELL", "DISPLAY", "TERM", "XDG_RUNTIME_DIR", "XDG_CACHE_HOME", "XDG_CURRENT_DESKTOP", "USER", "LOGNAME", "PWD", "OLDPWD", "SHLVL", "_", "OSU_RIGA", "LANG", "LANGUAGE", "TMPDIR", "TEMP", "TMP" };
void env_init(char **e) {
    static const WCHAR *const d[][2] = { { L"QT_QUICK_BACKEND", L"software" }, { L"QT_QPA_PLATFORM", L"windows:fontengine=gdi" }, { L"SystemDrive", L"C:" }, { L"SystemRoot", L"C:\\Windows" }, { L"windir", L"C:\\Windows" }, { L"PATH", L"C:\\Windows\\System32;C:\\Windows" }, { L"PATHEXT", L".COM;.EXE;.BAT;.CMD" }, { L"TEMP", L"C:\\Users\\utente\\AppData\\Local\\Temp" }, { L"TMP", L"C:\\Users\\utente\\AppData\\Local\\Temp" }, { L"USERPROFILE", L"C:\\Users\\utente" }, { L"USERNAME", L"utente" }, { L"HOMEDRIVE", L"C:" }, { L"HOMEPATH", L"\\Users\\utente" }, { L"APPDATA", L"C:\\Users\\utente\\AppData\\Roaming" }, { L"LOCALAPPDATA", L"C:\\Users\\utente\\AppData\\Local" }, { L"ProgramFiles", L"C:\\Program Files" }, { L"ProgramW6432", L"C:\\Program Files" }, { L"CommonProgramW6432", L"C:\\Program Files\\Common Files" }, { L"ProgramFiles(x86)", L"C:\\Program Files (x86)" }, { L"ProgramData", L"C:\\ProgramData" }, { L"ALLUSERSPROFILE", L"C:\\ProgramData" }, { L"PUBLIC", L"C:\\Users\\Public" }, { L"COMPUTERNAME", L"UNIVERSALE" }, { L"OS", L"Windows_NT" }, { L"ComSpec", L"C:\\Windows\\System32\\cmd.exe" }, { L"NUMBER_OF_PROCESSORS", L"1" }, { L"PROCESSOR_ARCHITECTURE", RVA64 ? L"AMD64" : L"x86" } };
    for (int i = 0; i < LEN(d); i++) eset(d[i][0], d[i][1]);
    for (; e && *e; e++) { char *q = strchr(*e, '='); if (!q || q == *e) continue; char k[128]; int n = (int)(q - *e); if (n > 126) continue; memcpy(k, *e, n); k[n] = 0; int skip = !strncmp(k, "XDG_", 4) || !strncmp(k, "GTK_", 4) || !strncmp(k, "GDK_", 4) || !strncmp(k, "GIO_", 4); /* percorsi di Linux: qui porterebbero fuori strada */ for (int i = 0; i < LEN(hide); i++) if (!strcmp(hide[i], k)) skip = 1; const char *kk = k; if (!strncmp(k, "WIN_", 4)) { kk = k + 4; skip = 0; } if (skip) continue; WCHAR *a = U2W(kk), *b = U2W(q + 1); eset(a, b); xfree(a); xfree(b); }
}
DWORD WINAPI GetEnvironmentVariableW(LPCWSTR k, LPWSTR o, DWORD n) { lock(&el); for (int i = 0; i < nev; i++) if (!_wcsicmp(evs[i].k, k)) { DWORD r = outs(evs[i].v, o, n); unlock(&el); SetLastError(0); return r; } unlock(&el); FAIL(ERROR_ENVVAR_NOT_FOUND, 0); }
DWORD WINAPI GetEnvironmentVariableA(LPCSTR k, LPSTR o, DWORD n) { WCHAR *w = A2W(k); DWORD r = 0; int f = 0; lock(&el); for (int i = 0; i < nev; i++) if (!_wcsicmp(evs[i].k, w)) { r = outsA(evs[i].v, o, n); f = 1; break; } unlock(&el); xfree(w); SetLastError(f ? 0 : ERROR_ENVVAR_NOT_FOUND); return r; }
BOOL WINAPI SetEnvironmentVariableW(LPCWSTR k, LPCWSTR v) { if (uenv("OSU_ECC")) { char *a = W2U(k), *b = W2U(v ? v : L"(tolta)"); LOG("ambiente %s=%s", a, b); xfree(a); xfree(b); } eset(k, v); return TRUE; }
BOOL WINAPI SetEnvironmentVariableA(LPCSTR k, LPCSTR v) { WCHAR *a = A2W(k), *b = v ? A2W(v) : 0; eset(a, b); xfree(a); xfree(b); return TRUE; }
LPWCH WINAPI GetEnvironmentStringsW(void) { lock(&el); int n = 2; for (int i = 0; i < nev; i++) n += wcslen(evs[i].k) + wcslen(evs[i].v) + 2; WCHAR *r = xmalloc(n * 2), *o = r; for (int i = 0; i < nev; i++) { wcscpy(o, evs[i].k); wcscat(o, L"="); wcscat(o, evs[i].v); o += wcslen(o) + 1; } *o++ = 0; *o = 0; unlock(&el); return r; }
#undef GetEnvironmentStrings
LPCH WINAPI GetEnvironmentStringsA(void) { WCHAR *w = GetEnvironmentStringsW(); int n = 0; while (w[n] || w[n + 1]) n++; n += 2; char *a = xmalloc(n); WideCharToMultiByte(0, 0, w, n, a, n, 0, 0); xfree(w); return a; }
LPCH WINAPI GetEnvironmentStrings(void) { return GetEnvironmentStringsA(); }
BOOL WINAPI FreeEnvironmentStringsW(LPWCH p) { xfree(p); return TRUE; }
BOOL WINAPI FreeEnvironmentStringsA(LPCH p) { xfree(p); return TRUE; }
DWORD WINAPI ExpandEnvironmentStringsW(LPCWSTR s, LPWSTR o, DWORD n) { DWORD k = 0; WCHAR nm[256], v[2048]; while (*s) { const WCHAR *e; if (*s == '%' && (e = wcschr(s + 1, '%')) && e - s < 250) { memcpy(nm, s + 1, (e - s - 1) * 2); nm[e - s - 1] = 0; DWORD l = GetEnvironmentVariableW(nm, v, 2048); if (l) { for (DWORD i = 0; i < l; i++, k++) if (k < n) o[k] = v[i]; s = e + 1; continue; } } if (k < n) o[k] = *s; k++; s++; } if (k < n) o[k] = 0; return k + 1; }
DWORD WINAPI ExpandEnvironmentStringsA(LPCSTR s, LPSTR o, DWORD n) { WCHAR *w = A2W(s), *t = xmalloc(65536); ExpandEnvironmentStringsW(w, t, 32768); DWORD l = wcslen(t) + 1; if (n) outA(t, o, n); xfree(w); xfree(t); return l; }
int env_count(void) { return nev; } WCHAR *env_k(int i) { return evs[i].k; } WCHAR *env_v(int i) { return evs[i].v; }

// ---------------- tempo ----------------
void WINAPI GetSystemTimeAsFileTime(LPFILETIME f) { *(u64 *)f = real_100ns(); }
void WINAPI GetSystemTimePreciseAsFileTime(LPFILETIME f) { *(u64 *)f = real_100ns(); }
void WINAPI GetSystemTime(LPSYSTEMTIME s) { FILETIME f; GetSystemTimeAsFileTime(&f); FileTimeToSystemTime(&f, s); }
static i64 days(i64 y, int m, int d) { y -= m <= 2; i64 e = (y >= 0 ? y : y - 399) / 400; int yo = (int)(y - e * 400), doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1; return e * 146097 + yo * 365 + yo / 4 - yo / 100 + doy - 719468; }
BOOL WINAPI FileTimeToSystemTime(const FILETIME *f, LPSYSTEMTIME s) {
    u64 t = *(u64 *)f; if (t >> 63) FAIL(ERROR_INVALID_PARAMETER, FALSE); u64 ms = t / 10000; s->wMilliseconds = ms % 1000; u64 sec = ms / 1000; s->wSecond = sec % 60; s->wMinute = sec / 60 % 60; s->wHour = sec / 3600 % 24; i64 d = sec / 86400; s->wDayOfWeek = (WORD)((d + 1) % 7); i64 z = d - 134774 + 719468, e = z / 146097; int doe = (int)(z - e * 146097), yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365, doy = doe - (365 * yoe + yoe / 4 - yoe / 100), mp = (5 * doy + 2) / 153; s->wDay = doy - (153 * mp + 2) / 5 + 1; s->wMonth = mp < 10 ? mp + 3 : mp - 9; s->wYear = (WORD)(yoe + e * 400 + (s->wMonth <= 2)); return TRUE;
}
BOOL WINAPI SystemTimeToFileTime(const SYSTEMTIME *s, LPFILETIME f) { if (s->wMonth < 1 || s->wMonth > 12 || s->wDay < 1 || s->wDay > 31) FAIL(ERROR_INVALID_PARAMETER, FALSE); *(u64 *)f = (u64)((days(s->wYear, s->wMonth, s->wDay) + 134774) * 86400 + s->wHour * 3600 + s->wMinute * 60 + s->wSecond) * 10000000 + s->wMilliseconds * 10000; return TRUE; }
// Ora italiana: ora legale tra l'ultima domenica di marzo e l'ultima di ottobre, all'1 UTC.
static int dst(u64 ft_) { SYSTEMTIME s; FileTimeToSystemTime((FILETIME *)&ft_, &s); if (s.wMonth < 3 || s.wMonth > 10) return 0; if (s.wMonth > 3 && s.wMonth < 10) return 1; int wd = s.wDayOfWeek, last = s.wDay - wd; while (last + 7 <= 31) last += 7; int after = s.wDay > last || (s.wDay == last && s.wHour >= 1); return s.wMonth == 3 ? after : !after; }
i64 tz_off(u64 utc) { return (i64)(1 + dst(utc)) * 36000000000ll; }
BOOL WINAPI FileTimeToLocalFileTime(const FILETIME *f, LPFILETIME l) { u64 t = *(u64 *)f; *(u64 *)l = t + tz_off(t); return TRUE; }
BOOL WINAPI LocalFileTimeToFileTime(const FILETIME *l, LPFILETIME f) { u64 t = *(u64 *)l; u64 u = t - 36000000000ull; *(u64 *)f = t - tz_off(u); return TRUE; }
void WINAPI GetLocalTime(LPSYSTEMTIME s) { FILETIME f; GetSystemTimeAsFileTime(&f); FileTimeToLocalFileTime(&f, &f); FileTimeToSystemTime(&f, s); }
BOOL WINAPI SetLocalTime(const SYSTEMTIME *s) { FAIL(ERROR_PRIVILEGE_NOT_HELD, FALSE); }
BOOL WINAPI SetSystemTime(const SYSTEMTIME *s) { FAIL(ERROR_PRIVILEGE_NOT_HELD, FALSE); }
DWORD WINAPI GetTimeZoneInformation(LPTIME_ZONE_INFORMATION z) { memset(z, 0, sizeof *z); z->Bias = -60; wcscpy(z->StandardName, L"ora solare Europa occidentale"); wcscpy(z->DaylightName, L"ora legale Europa occidentale"); z->StandardDate = (SYSTEMTIME) { 0, 10, 0, 5, 3 }; z->DaylightDate = (SYSTEMTIME) { 0, 3, 0, 5, 2 }; z->DaylightBias = -60; return dst(real_100ns()) ? TIME_ZONE_ID_DAYLIGHT : TIME_ZONE_ID_STANDARD; }
DWORD WINAPI GetDynamicTimeZoneInformation(PDYNAMIC_TIME_ZONE_INFORMATION z) { memset(z, 0, sizeof *z); DWORD r = GetTimeZoneInformation((void *)z); wcscpy(z->TimeZoneKeyName, L"W. Europe Standard Time"); return r; }
BOOL WINAPI GetTimeZoneInformationForYear(USHORT y, PDYNAMIC_TIME_ZONE_INFORMATION d, LPTIME_ZONE_INFORMATION z) { GetTimeZoneInformation(z); return TRUE; }
BOOL WINAPI SystemTimeToTzSpecificLocalTime(const TIME_ZONE_INFORMATION *z, const SYSTEMTIME *u, LPSYSTEMTIME l) { FILETIME f; if (!SystemTimeToFileTime(u, &f)) return FALSE; FileTimeToLocalFileTime(&f, &f); return FileTimeToSystemTime(&f, l); }
BOOL WINAPI TzSpecificLocalTimeToSystemTime(const TIME_ZONE_INFORMATION *z, const SYSTEMTIME *l, LPSYSTEMTIME u) { FILETIME f; if (!SystemTimeToFileTime(l, &f)) return FALSE; LocalFileTimeToFileTime(&f, &f); return FileTimeToSystemTime(&f, u); }
LONG WINAPI CompareFileTime(const FILETIME *a, const FILETIME *b) { u64 x = *(u64 *)a, y = *(u64 *)b; return x < y ? -1 : x > y; }
BOOL WINAPI FileTimeToDosDateTime(const FILETIME *f, LPWORD d, LPWORD t) { SYSTEMTIME s; if (!FileTimeToSystemTime(f, &s) || s.wYear < 1980) return FALSE; *d = (s.wYear - 1980) << 9 | s.wMonth << 5 | s.wDay; *t = s.wHour << 11 | s.wMinute << 5 | s.wSecond / 2; return TRUE; }
BOOL WINAPI DosDateTimeToFileTime(WORD d, WORD t, LPFILETIME f) { SYSTEMTIME s = { (d >> 9) + 1980, d >> 5 & 15, 0, d & 31, t >> 11, t >> 5 & 63, (t & 31) * 2, 0 }; return SystemTimeToFileTime(&s, f); }
DWORD WINAPI GetTickCount(void) { return (DWORD)(now_ns() / 1000000); }
ULONGLONG WINAPI GetTickCount64(void) { return now_ns() / 1000000; }
BOOL WINAPI QueryPerformanceCounter(LARGE_INTEGER *c) { c->QuadPart = now_ns() / 100; return TRUE; }
BOOL WINAPI QueryPerformanceFrequency(LARGE_INTEGER *c) { c->QuadPart = 10000000; return TRUE; }
BOOL WINAPI QueryUnbiasedInterruptTime(PULONGLONG t) { *t = now_ns() / 100; return TRUE; }
BOOL WINAPI GetSystemTimeAdjustment(PDWORD a, PDWORD b, PBOOL c) { *a = *b = 156250; *c = TRUE; return TRUE; }
BOOL WINAPI GetSystemTimes(LPFILETIME i, LPFILETIME k, LPFILETIME u) { u64 t = now_ns() / 100; if (i) *(u64 *)i = t; if (k) *(u64 *)k = t; if (u) *(u64 *)u = 0; return TRUE; }
BOOL WINAPI GetProcessTimes(HANDLE h, LPFILETIME c, LPFILETIME e, LPFILETIME k, LPFILETIME u) { KTime t; sys2(S_CLOCK_GETTIME, 2, P(&t)); static u64 st; if (!st) st = real_100ns(); *(u64 *)c = st; *(u64 *)e = 0; *(u64 *)k = 0; *(u64 *)u = t.s * 10000000 + t.ns / 100; return TRUE; }
static int datefmt(const SYSTEMTIME *s, const WCHAR *f, WCHAR *o, int cap, int time) {
    int k = 0; WCHAR t[80];
#define PUT(x) do { const WCHAR *q_ = (x); while (*q_) { if (k < cap) o[k] = *q_; k++; q_++; } } while (0)
    while (*f) { WCHAR c = *f; int n = 1; if (c == '\'') { f++; while (*f && *f != '\'') { t[0] = *f++; t[1] = 0; PUT(t); } if (*f) f++; continue; } while (f[n] == c) n++; t[0] = 0; int hit = 1;
        if (c == 'd') { if (n < 3) sfW(t, 80, n == 2 ? L"%02d" : L"%d", s->wDay); else { FILETIME ft_; SYSTEMTIME z = *s; SystemTimeToFileTime(&z, &ft_); FileTimeToSystemTime(&ft_, &z); GetLocaleInfoW(0, (n == 3 ? LOCALE_SABBREVDAYNAME1 : LOCALE_SDAYNAME1) + (z.wDayOfWeek + 6) % 7, t, 80); } }
        else if (c == 'M') { if (n < 3) sfW(t, 80, n == 2 ? L"%02d" : L"%d", s->wMonth); else GetLocaleInfoW(0, (n == 3 ? LOCALE_SABBREVMONTHNAME1 : LOCALE_SMONTHNAME1) + s->wMonth - 1, t, 80); }
        else if (c == 'y') { if (n < 3) sfW(t, 80, L"%02d", s->wYear % 100); else sfW(t, 80, L"%d", s->wYear); } else if (c == 'H') sfW(t, 80, n == 2 ? L"%02d" : L"%d", s->wHour); else if (c == 'h') sfW(t, 80, n == 2 ? L"%02d" : L"%d", (s->wHour + 11) % 12 + 1); else if (c == 'm') sfW(t, 80, n == 2 ? L"%02d" : L"%d", s->wMinute); else if (c == 's') sfW(t, 80, n == 2 ? L"%02d" : L"%d", s->wSecond); else if (c == 't') { if (time) sfW(t, 80, L"%s", s->wHour < 12 ? L"AM" : L"PM"); } else if (c == 'g') ; else hit = 0;
        if (hit) { PUT(t); f += n; } else { t[0] = c; t[1] = 0; PUT(t); f++; } }
    if (k < cap) o[k] = 0; return k + 1;
}
int WINAPI GetDateFormatW(LCID l, DWORD f, const SYSTEMTIME *s, LPCWSTR p, LPWSTR o, int n) { SYSTEMTIME t; if (!s) { GetLocalTime(&t); s = &t; } return datefmt(s, p ? p : f & DATE_LONGDATE ? L"dddd d MMMM yyyy" : L"dd/MM/yyyy", o, n, 0); }
int WINAPI GetTimeFormatW(LCID l, DWORD f, const SYSTEMTIME *s, LPCWSTR p, LPWSTR o, int n) { SYSTEMTIME t; if (!s) { GetLocalTime(&t); s = &t; } return datefmt(s, p ? p : f & TIME_NOSECONDS ? L"HH:mm" : L"HH:mm:ss", o, n, 1); }
int WINAPI GetDateFormatEx(LPCWSTR l, DWORD f, const SYSTEMTIME *s, LPCWSTR p, LPWSTR o, int n, LPCWSTR c) { return GetDateFormatW(0, f, s, p, o, n); }
int WINAPI GetTimeFormatEx(LPCWSTR l, DWORD f, const SYSTEMTIME *s, LPCWSTR p, LPWSTR o, int n) { return GetTimeFormatW(0, f, s, p, o, n); }
int WINAPI GetDateFormatA(LCID l, DWORD f, const SYSTEMTIME *s, LPCSTR p, LPSTR o, int n) { WCHAR *w = p ? A2W(p) : 0, t[256]; int r = GetDateFormatW(l, f, s, w, t, 256); xfree(w); if (n) outA(t, o, n); return r; }
int WINAPI GetTimeFormatA(LCID l, DWORD f, const SYSTEMTIME *s, LPCSTR p, LPSTR o, int n) { WCHAR *w = p ? A2W(p) : 0, t[256]; int r = GetTimeFormatW(l, f, s, w, t, 256); xfree(w); if (n) outA(t, o, n); return r; }
int WINAPI GetNumberFormatW(LCID l, DWORD f, LPCWSTR v, const NUMBERFMTW *p, LPWSTR o, int n) { WCHAR t[200]; int k = 0, neg = *v == '-'; if (neg) t[k++] = *v++; int il = 0; while (v[il] && v[il] != '.') il++; for (int i = 0; i < il; i++) { t[k++] = v[i]; if ((il - i - 1) && (il - i - 1) % 3 == 0) t[k++] = '.'; } int nd = p ? p->NumDigits : 2; if (nd) { t[k++] = ','; for (int i = 0; i < nd; i++) t[k++] = v[il] && v[il + 1] ? (v[il + 1 + i] ? v[il + 1 + i] : '0') : '0'; } t[k++] = 0; if (n) { if (n < k) FAIL(ERROR_INSUFFICIENT_BUFFER, 0); wcscpy(o, t); } return k; }

// ---------------- processi ----------------
extern char **uenvp(void);
int is_console_exe(const char *u) { i64 fd = sys3(S_OPEN, P(u), 0x80000, 0); if (fd < 0) return -1; u8 b[1024]; i64 n = sys4(S_PREAD, fd, P(b), 1024, 0); sys1(S_CLOSE, fd); if (n < 256 || b[0] != 'M' || b[1] != 'Z') return -1; u32 o = *(u32 *)(b + 60); if (o > 900) return 0; return *(u16 *)(b + o + 24 + 68) == 3; }
int g_eleva; // il prossimo programma avviato ha i permessi di amministratore (ShellExecute con "runas")
i64 spawn(char **av, char **ev, int fds[3], const char *cd, int newcon) {
    int p[2]; sys2(S_PIPE2, P(p), 0x80000); u64 a64[256], e64[512]; int n = 0; for (; av[n] && n < 255; n++) a64[n] = P(av[n]); a64[n] = 0; n = 0; for (; ev[n] && n < 510; n++) e64[n] = P(ev[n]); if (g_eleva) e64[n++] = P("OSU_AMMINISTRA=1"); e64[n] = 0;
    i64 pid = sys0(S_FORK);
    if (pid == 0) {
        for (int i = 0; i < 3; i++) if (fds && fds[i] >= 0) fds[i] = (int)sc(S_FCNTL, fds[i], 0, 20, 0, 0, 0);
        for (int i = 0; i < 3; i++) if (fds && fds[i] >= 0) { sys2(S_DUP2, fds[i], i); sys1(S_CLOSE, fds[i]); }
        if (cd) sys1(S_CHDIR, P(cd)); i64 r = sys3(S_EXECVE, a64[0], P(a64), P(e64)); int e = (int)r; sys3(S_WRITE, p[1], P(&e), 4); sys1(S_EXIT_GROUP, 127);
    }
    sys1(S_CLOSE, p[1]); int e = 0; if (pid > 0 && sys3(S_READ, p[0], P(&e), 4) == 4) { int st; sys4(S_WAIT4, pid, P(&st), 0, 0); pid = e; } sys1(S_CLOSE, p[0]); return pid;
}
static char **child_env(const WCHAR *line, LPVOID env, DWORD fl) { // ambiente Windows -> variabili WIN_
    char **o = xalloc(600 * sizeof *o); int n = 0; static const char *const keep[] = { "HOME", "DISPLAY", "XDG_RUNTIME_DIR", "USER", "LANG", "OSU_FINESTRA", "OSU_FONT", "OSU_FORZA", "TERM", "OSU_AMMINISTRA", "TRACCIA", "OSU_ECC", "OSU_DEBUG" }; char *p;
    for (int i = 0; i < LEN(keep); i++) if ((p = uenv(keep[i]))) { char *t = xmalloc(strlen(p) + 32); strcpy(t, keep[i]); strcat(t, "="); strcat(t, p); o[n++] = t; } o[n++] = "PATH=/usr/local/bin:/usr/bin:/bin";
    WCHAR *w = env && fl & CREATE_UNICODE_ENVIRONMENT ? env : 0, *own = 0; if (!w && !env) own = w = GetEnvironmentStringsW(); if (!w) { char *a = env; int k = 0; while (a[k] || a[k + 1]) k++; own = w = xmalloc(k * 2 + 4); MultiByteToWideChar(0, 0, a, k + 2, w, k + 2); }
    for (; *w && n < 590; w += wcslen(w) + 1) { if (*w == '=') continue; char *a = W2U(w), *t = xmalloc(strlen(a) + 5); strcpy(t, "WIN_"); strcat(t, a); xfree(a); o[n++] = t; } xfree(own);
    if (line) { char *a = W2U(line), *t = xmalloc(strlen(a) + 16); strcpy(t, "OSU_RIGA="); strcat(t, a); xfree(a); o[n++] = t; } return o;
}
static void proc_info(i64 pid, LPPROCESS_INFORMATION pi) { Obj *o = onew(O_PROC); o->id = (u32)pid; Obj *th = onew(O_THREAD); th->id = (u32)pid; if (pi) { pi->hProcess = hnew(o); pi->hThread = hnew(th); pi->dwProcessId = pi->dwThreadId = (DWORD)pid; } }
i64 osu_msiexec(const WCHAR *riga); int osu_burn_no(const char *u);
BOOL WINAPI CreateProcessW(LPCWSTR app, LPWSTR cmd, LPSECURITY_ATTRIBUTES pa, LPSECURITY_ATTRIBUTES ta, BOOL inh, DWORD fl, LPVOID env, LPCWSTR dir, LPSTARTUPINFOW si, LPPROCESS_INFORMATION pi) {
    WCHAR f[1024], full[1024]; char *u = 0; gui_flush();
    { const WCHAR *l = cmd ? cmd : app, *q = app ? app : cmd; for (; *q; q++) if (!_wcsnicmp(q, L"msiexec", 7) && (q == (app ? app : cmd) || wcschr(L"\\/\" ", q[-1]))) { i64 pid = osu_msiexec(l); if (pid <= 0) FAIL(kerr(pid), FALSE); proc_info(pid, pi); return TRUE; } else if (!app && *q == ' ' && *cmd != '"') break; }
    // regsvr32 registra una libreria nel sistema: qui non c'e' niente da registrare, e chi installa deve poter proseguire.
    { const WCHAR *q = app ? app : cmd; for (; *q; q++) if (!_wcsnicmp(q, L"regsvr32", 8) && (q == (app ? app : cmd) || wcschr(L"\\/\" ", q[-1]))) { char *av[] = { "/bin/true", 0 }; int fd3[3] = { -1, -1, -1 }; i64 pid = spawn(av, uenvp(), fd3, 0, 0); if (pid <= 0) FAIL(kerr(pid), FALSE); proc_info(pid, pi); return TRUE; } else if (!app && *q == ' ' && *cmd != '"') break; }
    if (app) { wcsncpy(f, app, 1023); f[1023] = 0; if (GetFileAttributesW(f) == INVALID_FILE_ATTRIBUTES && !wcschr(f, '.')) wcscat(f, L".exe"); u = upath(f); }
    else { const WCHAR *p = cmd; while (*p == ' ') p++; int ok = 0;
        if (*p == '"') { const WCHAR *e = wcschr(p + 1, '"'); int n = e ? (int)(e - p - 1) : wcslen(p + 1); if (n > 1000) n = 1000; memcpy(f, p + 1, n * 2); f[n] = 0; ok = SearchPathW(0, f, L".exe", 1024, full, 0) || (wcschr(f, '\\') && GetFullPathNameW(f, 1024, full, 0)); }
        else for (int n = 0; !ok; n++) if (!p[n] || p[n] == ' ') { memcpy(f, p, n * 2); f[n] = 0; for (int k = 0; k < 2 && !ok; k++) { if (k) wcscat(f, L".exe"); DWORD a = GetFileAttributesW(f); if (wcschr(f, '\\') && a != INVALID_FILE_ATTRIBUTES && !(a & 16)) { GetFullPathNameW(f, 1024, full, 0); ok = 1; } else if (!wcschr(f, '\\') && SearchPathW(0, f, 0, 1024, full, 0)) ok = 1; } if (!p[n]) break; }
        if (!ok) FAIL(ERROR_FILE_NOT_FOUND, FALSE); u = upath(full); }
    KStat s; if (!u || kstat(u, &s) < 0) { xfree(u); FAIL(ERROR_FILE_NOT_FOUND, FALSE); }
    if (osu_burn_no(u)) { xfree(u); FAIL(ERROR_INSTALL_SERVICE_FAILURE, FALSE); }
    int con = is_console_exe(u); if (con < 0) { xfree(u); FAIL(ERROR_BAD_EXE_FORMAT, FALSE); }
    WCHAR *line = cmd ? wdup(cmd) : 0; if (!line) { line = xmalloc((wcslen(f) + 3) * 2); wcscpy(line, L"\""); wcscat(line, f); wcscat(line, L"\""); }
    int fds[3] = { 0, 1, 2 }; if (si && si->dwFlags & STARTF_USESTDHANDLES) { HANDLE h[3] = { si->hStdInput, si->hStdOutput, si->hStdError }; for (int i = 0; i < 3; i++) { Obj *o = h[i] && h[i] != INVALID_HANDLE_VALUE ? hget(h[i], O_FILE) : 0; fds[i] = o ? o->fd : -1; } } else for (int i = 0; i < 3; i++) { Obj *o = std_[i] ? hget(std_[i], O_FILE) : 0; if (o) fds[i] = o->fd; }
    char *av[] = { "/usr/local/bin/osu-windows", "--figlio", u, 0 }; char **ev = child_env(line, env, fl); char *cd = dir ? upath(dir) : 0;
    KStat t; i64 pid = kstat(av[0], &t) >= 0 && kstat("/bin/bash", &t) >= 0 ? spawn(av, ev, fds, cd, 0) : spawn(av + 2, ev, fds, cd, 0); xfree(cd); xfree(line); xfree(u);
    if (pid <= 0) FAIL(pid == -8 ? ERROR_BAD_EXE_FORMAT : kerr(pid), FALSE);
    proc_info(pid, pi); return TRUE;
}
BOOL WINAPI CreateProcessA(LPCSTR app, LPSTR cmd, LPSECURITY_ATTRIBUTES pa, LPSECURITY_ATTRIBUTES ta, BOOL inh, DWORD fl, LPVOID env, LPCSTR dir, LPSTARTUPINFOA si, LPPROCESS_INFORMATION pi) { WCHAR *a = app ? A2W(app) : 0, *c = cmd ? A2W(cmd) : 0, *d = dir ? A2W(dir) : 0; STARTUPINFOW w; memcpy(&w, si, sizeof w); BOOL r = CreateProcessW(a, c, pa, ta, inh, fl, env, d, &w, pi); DWORD e = GetLastError(); xfree(a); xfree(c); xfree(d); SetLastError(e); return r; }
UINT WINAPI WinExec(LPCSTR c, UINT s) { STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char *t = xmalloc(strlen(c) + 1); strcpy(t, c); BOOL r = CreateProcessA(0, t, 0, 0, 0, 0, 0, 0, &si, &pi); xfree(t); if (!r) return 2; CloseHandle(pi.hProcess); CloseHandle(pi.hThread); return 33; }
BOOL WINAPI GetExitCodeProcess(HANDLE h, LPDWORD c) { if (h == GetCurrentProcess()) { *c = STILL_ACTIVE; return TRUE; } Obj *o = hget(h, O_PROC); if (!o) return FALSE; obj_ready(o, 0); *c = o->done ? o->code : STILL_ACTIVE; return TRUE; }
int osu_vivo(u32 p);
// Un altro processo: la maniglia serve per aspettarne la fine, chiederne il codice d'uscita o chiuderlo.
HANDLE WINAPI OpenProcess(DWORD a, BOOL i, DWORD id) { if (id == GetCurrentProcessId()) return GetCurrentProcess(); if (!id || !osu_vivo(id)) FAIL(ERROR_INVALID_PARAMETER, 0); Obj *o = onew(O_PROC); o->id = id; return hnew(o); }
DWORD WINAPI GetProcessId(HANDLE h) { if (h == GetCurrentProcess()) return GetCurrentProcessId(); Obj *o = hget(h, O_PROC); return o ? o->id : 0; }
void WINAPI GetStartupInfoW(LPSTARTUPINFOW s) { memset(s, 0, sizeof *s); s->cb = sizeof *s; s->lpDesktop = L"Winsta0\\Default"; s->lpTitle = L""; s->wShowWindow = SW_SHOWNORMAL; s->hStdInput = std_[0]; s->hStdOutput = std_[1]; s->hStdError = std_[2]; }
void WINAPI GetStartupInfoA(LPSTARTUPINFOA s) { GetStartupInfoW((LPSTARTUPINFOW)s); s->lpDesktop = "Winsta0\\Default"; s->lpTitle = ""; }
BOOL WINAPI InitializeProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST l, DWORD n, DWORD f, PSIZE_T s) { *s = 64; if (!l) FAIL(ERROR_INSUFFICIENT_BUFFER, FALSE); return TRUE; }
BOOL WINAPI UpdateProcThreadAttribute(LPPROC_THREAD_ATTRIBUTE_LIST l, DWORD f, DWORD_PTR a, PVOID v, SIZE_T s, PVOID p, PSIZE_T r) { return TRUE; }
void WINAPI DeleteProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST l) {}
HANDLE WINAPI CreateJobObjectW(LPSECURITY_ATTRIBUTES a, LPCWSTR n) { return CreateEventW(0, TRUE, FALSE, 0); }
HANDLE WINAPI CreateJobObjectA(LPSECURITY_ATTRIBUTES a, LPCSTR n) { return CreateEventW(0, TRUE, FALSE, 0); }
BOOL WINAPI AssignProcessToJobObject(HANDLE j, HANDLE p) { return TRUE; }
BOOL WINAPI SetInformationJobObject(HANDLE j, JOBOBJECTINFOCLASS c, LPVOID p, DWORD n) { return TRUE; }
BOOL WINAPI IsProcessInJob(HANDLE p, HANDLE j, PBOOL r) { *r = FALSE; return TRUE; }
BOOL WINAPI TerminateJobObject(HANDLE j, UINT c) { return TRUE; }

// ---------------- console ----------------
// La console e' un terminale con sequenze ANSI.
static DWORD cmode_in = ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_EXTENDED_FLAGS, cmode_out = ENABLE_PROCESSED_OUTPUT | ENABLE_WRAP_AT_EOL_OUTPUT; static WORD cattr = 7; static u32 tio0[16]; static int tio_ok; static UINT ccp = 850, ccpi = 850; static PHANDLER_ROUTINE ctrl_h[16]; static int nctrl; static COORD ccur;
static int istty(int fd) { u32 t[16]; return fd >= 0 && sys3(S_IOCTL, fd, 0x5401, P(t)) >= 0; }
static int htty(HANDLE h) { Obj *o = hget(h, O_FILE); return o && istty(o->fd); }
static void ttymode(DWORD m) { u32 t[16]; if (sys3(S_IOCTL, 0, 0x5401, P(t)) < 0) return; if (!tio_ok) { memcpy(tio0, t, sizeof t); tio_ok = 1; } u32 l = t[3] & ~(1u | 2 | 8); if (m & ENABLE_PROCESSED_INPUT) l |= 1; if (m & ENABLE_LINE_INPUT) l |= 2; if (m & ENABLE_ECHO_INPUT) l |= 8; t[3] = l; u8 *cc = (u8 *)(t + 4) + 1; if (!(m & ENABLE_LINE_INPUT)) { cc[6] = 1; cc[5] = 0; } sys3(S_IOCTL, 0, 0x5402, P(t)); }
void console_restore(void) { if (tio_ok) sys3(S_IOCTL, 0, 0x5402, P(tio0)); if (cattr != 7 && istty(1)) sys3(S_WRITE, 1, P("\033[0m"), 4); }
BOOL WINAPI GetConsoleMode(HANDLE h, LPDWORD m) { Obj *o = hget(h, O_FILE); if (!o || !istty(o->fd)) FAIL(ERROR_INVALID_HANDLE, FALSE); *m = h == std_[0] ? cmode_in : cmode_out; return TRUE; }
BOOL WINAPI SetConsoleMode(HANDLE h, DWORD m) { Obj *o = hget(h, O_FILE); if (!o || !istty(o->fd)) FAIL(ERROR_INVALID_HANDLE, FALSE); if (h == std_[0]) { cmode_in = m; ttymode(m); } else cmode_out = m; return TRUE; }
static BOOL cput(int fd, const WCHAR *s, DWORD n) { int k = WideCharToMultiByte(CP_UTF8, 0, s, n, 0, 0, 0, 0); char *b = xmalloc(k + 1); WideCharToMultiByte(CP_UTF8, 0, s, n, b, k, 0, 0); int o = 0; while (o < k) { i64 r = sys3(S_WRITE, fd, P(b + o), k - o); if (r <= 0) break; o += (int)r; } xfree(b); return TRUE; }
BOOL WINAPI WriteConsoleW(HANDLE h, CONST VOID *s, DWORD n, LPDWORD w, LPVOID r) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; if (n) cput(o->fd, s, n); if (w) *w = n; return TRUE; }
BOOL WINAPI WriteConsoleA(HANDLE h, CONST VOID *s, DWORD n, LPDWORD w, LPVOID r) { WCHAR *t = xmalloc(n * 2 + 2); int k = n ? MultiByteToWideChar(ccp, 0, s, n, t, n) : 0; BOOL b = WriteConsoleW(h, t, k, 0, 0); xfree(t); if (w) *w = n; return b; }
BOOL WINAPI ReadConsoleW(HANDLE h, LPVOID b, DWORD n, LPDWORD r, LPVOID c) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; static char left[1024]; static int nl, ol; if (ol >= nl) { i64 k = sys3(S_READ, o->fd, P(left), 1000); if (k <= 0) { *r = 0; return k == 0; } nl = (int)k; ol = 0; if (nl && left[nl - 1] == '\n' && cmode_in & ENABLE_LINE_INPUT) { left[nl - 1] = '\r'; left[nl++] = '\n'; } } int take = nl - ol; if (take > (int)n) take = n; int k = MultiByteToWideChar(CP_UTF8, 0, left + ol, take, b, n); ol += take; *r = k; return TRUE; }
BOOL WINAPI ReadConsoleA(HANDLE h, LPVOID b, DWORD n, LPDWORD r, LPVOID c) { WCHAR *t = xmalloc(n * 2 + 2); DWORD k = 0; BOOL ok = ReadConsoleW(h, t, n, &k, c); *r = k ? WideCharToMultiByte(ccpi, 0, t, k, b, n, 0, 0) : 0; xfree(t); return ok; }
static void sz(int *c, int *r) { u16 w[4] = { 25, 80, 0, 0 }; sys3(S_IOCTL, 1, 0x5413, P(w)); if (!w[1]) { w[1] = 80; w[0] = 25; } *c = w[1]; *r = w[0]; }
static void curpos(void) { // chiede al terminale dove sta il cursore
    if (!istty(0) || !istty(1)) return; DWORD m = cmode_in; ttymode(0); sys3(S_WRITE, 1, P("\033[6n"), 4); char b[32]; int n = 0; KPoll p = { 0, 1, 0 }; while (n < 30 && sys3(S_POLL, P(&p), 1, 200) > 0) { if (sys3(S_READ, 0, P(b + n), 1) != 1) break; if (b[n++] == 'R') break; } ttymode(m); int i = 0, y = 0, x = 0; while (i < n && b[i] != '[') i++; i++; while (i < n && b[i] >= '0' && b[i] <= '9') y = y * 10 + b[i++] - '0'; i++; while (i < n && b[i] >= '0' && b[i] <= '9') x = x * 10 + b[i++] - '0'; if (x && y) { ccur.X = x - 1; ccur.Y = y - 1; }
}
BOOL WINAPI GetConsoleScreenBufferInfo(HANDLE h, PCONSOLE_SCREEN_BUFFER_INFO i) { if (!htty(h)) FAIL(ERROR_INVALID_HANDLE, FALSE); int c, r; sz(&c, &r); curpos(); i->dwSize.X = c; i->dwSize.Y = r; i->dwCursorPosition = ccur; i->wAttributes = cattr; i->srWindow = (SMALL_RECT) { 0, 0, c - 1, r - 1 }; i->dwMaximumWindowSize = i->dwSize; return TRUE; }
// I sedici colori della console di Windows.
static const COLORREF ccol[16] = { 0x0C0C0C, 0xDA3700, 0x0EA113, 0xDD963A, 0x1F0FC5, 0x981788, 0x009CC1, 0xCCCCCC, 0x767676, 0xFF783B, 0x0CC616, 0xD6D661, 0x5648E7, 0x9E00B4, 0xA5F1F9, 0xF2F2F2 };
BOOL WINAPI GetConsoleScreenBufferInfoEx(HANDLE h, PCONSOLE_SCREEN_BUFFER_INFOEX x) {
    CONSOLE_SCREEN_BUFFER_INFO i; if (x->cbSize < sizeof *x) FAIL(ERROR_INVALID_PARAMETER, FALSE); if (!GetConsoleScreenBufferInfo(h, &i)) return FALSE;
    x->dwSize = i.dwSize; x->dwCursorPosition = i.dwCursorPosition; x->wAttributes = i.wAttributes; x->srWindow = i.srWindow; x->dwMaximumWindowSize = i.dwMaximumWindowSize;
    x->wPopupAttributes = 0xF5; x->bFullscreenSupported = FALSE; memcpy(x->ColorTable, ccol, sizeof ccol); return TRUE;
}
BOOL WINAPI SetConsoleScreenBufferInfoEx(HANDLE h, PCONSOLE_SCREEN_BUFFER_INFOEX x) { if (!htty(h)) FAIL(ERROR_INVALID_HANDLE, FALSE); return SetConsoleTextAttribute(h, x->wAttributes); }
BOOL WINAPI SetConsoleCursorPosition(HANDLE h, COORD c) { char b[32]; int n = sfA(b, 32, "\033[%d;%dH", c.Y + 1, c.X + 1); sys3(S_WRITE, 1, P(b), n); ccur = c; return TRUE; }
static const char c2a[8] = { 0, 4, 2, 6, 1, 5, 3, 7 };
BOOL WINAPI SetConsoleTextAttribute(HANDLE h, WORD a) { if (!htty(h)) FAIL(ERROR_INVALID_HANDLE, FALSE); char b[40]; int n = (a & 0xFF) == 7 ? sfA(b, 40, "\033[0m") : sfA(b, 40, "\033[0;%d;%dm", (a & 8 ? 90 : 30) + c2a[a & 7], a & 0x70 || a & 0x80 ? (a & 0x80 ? 100 : 40) + c2a[a >> 4 & 7] : 49); Obj *o = hget(h, O_FILE); sys3(S_WRITE, o->fd, P(b), n); cattr = a; return TRUE; }
BOOL WINAPI FillConsoleOutputCharacterW(HANDLE h, WCHAR c, DWORD n, COORD p, LPDWORD w) { int cc, r; sz(&cc, &r); if (c == ' ' && n >= (DWORD)(cc * r - p.Y * cc - p.X) && !p.X && !p.Y) sys3(S_WRITE, 1, P("\033[2J"), 4); else { SetConsoleCursorPosition(h, p); if (n > 4000) n = 4000; WCHAR *t = xmalloc(n * 2); for (DWORD i = 0; i < n; i++) t[i] = c; cput(1, t, n); xfree(t); SetConsoleCursorPosition(h, p); } if (w) *w = n; return TRUE; }
BOOL WINAPI FillConsoleOutputCharacterA(HANDLE h, CHAR c, DWORD n, COORD p, LPDWORD w) { return FillConsoleOutputCharacterW(h, (u8)c, n, p, w); }
BOOL WINAPI FillConsoleOutputAttribute(HANDLE h, WORD a, DWORD n, COORD p, LPDWORD w) { if (w) *w = n; return TRUE; }
BOOL WINAPI GetConsoleCursorInfo(HANDLE h, PCONSOLE_CURSOR_INFO i) { i->dwSize = 25; i->bVisible = TRUE; return htty(h); }
BOOL WINAPI SetConsoleCursorInfo(HANDLE h, const CONSOLE_CURSOR_INFO *i) { if (htty(h)) sys3(S_WRITE, 1, P(i->bVisible ? "\033[?25h" : "\033[?25l"), 6); return TRUE; }
UINT WINAPI GetConsoleCP(void) { return ccpi; }
UINT WINAPI GetConsoleOutputCP(void) { return ccp; }
BOOL WINAPI SetConsoleCP(UINT c) { ccpi = c; return TRUE; }
BOOL WINAPI SetConsoleOutputCP(UINT c) { ccp = c; return TRUE; }
BOOL WINAPI SetConsoleTitleW(LPCWSTR t) { if (istty(1)) { cput(1, L"\033]0;", 4); cput(1, t, wcslen(t)); cput(1, L"\007", 1); } return TRUE; }
BOOL WINAPI SetConsoleTitleA(LPCSTR t) AW1(BOOL, t, SetConsoleTitleW(w))
DWORD WINAPI GetConsoleTitleW(LPWSTR o, DWORD n) { if (n) *o = 0; return 0; }
DWORD WINAPI GetConsoleTitleA(LPSTR o, DWORD n) { if (n) *o = 0; return 0; }
BOOL WINAPI SetConsoleCtrlHandler(PHANDLER_ROUTINE f, BOOL add) { if (f && add && nctrl < 16) ctrl_h[nctrl++] = f; return TRUE; }
BOOL WINAPI GenerateConsoleCtrlEvent(DWORD e, DWORD g) { return TRUE; }
int console_ctrl(void) { for (int i = nctrl - 1; i >= 0; i--) if (ctrl_h[i](CTRL_C_EVENT)) return 1; return 0; }
BOOL WINAPI AllocConsole(void) { return TRUE; }
BOOL WINAPI FreeConsole(void) { return TRUE; }
BOOL WINAPI AttachConsole(DWORD p) { if (istty(1)) return TRUE; FAIL(ERROR_INVALID_HANDLE, FALSE); }
HWND WINAPI GetConsoleWindow(void) { return 0; }
DWORD WINAPI GetConsoleProcessList(LPDWORD l, DWORD n) { if (n) *l = GetCurrentProcessId(); return 1; }
COORD WINAPI GetLargestConsoleWindowSize(HANDLE h) { int c, r; sz(&c, &r); COORD o = { c, r }; return o; }
BOOL WINAPI SetConsoleWindowInfo(HANDLE h, BOOL a, const SMALL_RECT *r) { return TRUE; }
BOOL WINAPI SetConsoleScreenBufferSize(HANDLE h, COORD c) { return TRUE; }
BOOL WINAPI GetNumberOfConsoleInputEvents(HANDLE h, LPDWORD n) { Obj *o = hget(h, O_FILE); if (!o) return FALSE; KPoll p = { o->fd, 1, 0 }; *n = sys3(S_POLL, P(&p), 1, 0) > 0; return TRUE; }
BOOL WINAPI FlushConsoleInputBuffer(HANDLE h) { sys3(S_IOCTL, 0, 0x540B, 0); return TRUE; }
static int ckey(INPUT_RECORD *r) { // un tasto dal terminale
    u8 c; if (sys3(S_READ, 0, P(&c), 1) != 1) return 0; memset(r, 0, sizeof *r); r->EventType = KEY_EVENT; KEY_EVENT_RECORD *k = &r->Event.KeyEvent; k->bKeyDown = TRUE; k->wRepeatCount = 1; WCHAR ch = c; int vk = 0;
    if (c >= 0xC2) { u8 b[4] = { c }; int n = c >= 0xF0 ? 3 : c >= 0xE0 ? 2 : 1; sys3(S_READ, 0, P(b + 1), n); WCHAR w[2]; MultiByteToWideChar(CP_UTF8, 0, (char *)b, n + 1, w, 2); ch = w[0]; }
    else if (c == 27) { KPoll p = { 0, 1, 0 }; vk = VK_ESCAPE; if (sys3(S_POLL, P(&p), 1, 20) > 0) { u8 b[8]; i64 n = sys3(S_READ, 0, P(b), 1); if (n == 1 && (b[0] == '[' || b[0] == 'O')) { sys3(S_READ, 0, P(b), 1); ch = 0; int num = 0; while (b[0] >= '0' && b[0] <= '9') { num = num * 10 + b[0] - '0'; sys3(S_READ, 0, P(b), 1); } switch (b[0]) { case 'A': vk = VK_UP; break; case 'B': vk = VK_DOWN; break; case 'C': vk = VK_RIGHT; break; case 'D': vk = VK_LEFT; break; case 'H': vk = VK_HOME; break; case 'F': vk = VK_END; break; case 'P': case 'Q': case 'R': case 'S': vk = VK_F1 + b[0] - 'P'; break; case '~': vk = num == 2 ? VK_INSERT : num == 3 ? VK_DELETE : num == 5 ? VK_PRIOR : num == 6 ? VK_NEXT : num == 1 ? VK_HOME : num == 4 ? VK_END : num >= 11 && num <= 15 ? VK_F1 + num - 11 : num >= 17 && num <= 21 ? VK_F6 + num - 17 : num == 23 || num == 24 ? VK_F11 + num - 23 : 0; break; } k->dwControlKeyState = ENHANCED_KEY; } } }
    else if (c == 127 || c == 8) { ch = 8; vk = VK_BACK; } else if (c == '\n' || c == '\r') { ch = '\r'; vk = VK_RETURN; } else if (c == 9) vk = VK_TAB; else if (c < 27) { vk = c + 64; k->dwControlKeyState = LEFT_CTRL_PRESSED; } else if (c >= 'a' && c <= 'z') vk = c - 32; else if ((c >= 'A' && c <= 'Z')) { vk = c; k->dwControlKeyState = SHIFT_PRESSED; } else if ((c >= '0' && c <= '9') || c == ' ') vk = c;
    k->wVirtualKeyCode = vk; k->uChar.UnicodeChar = ch; return 1;
}
static INPUT_RECORD ipeek; static int hpeek;
// Con ENABLE_VIRTUAL_TERMINAL_INPUT le sequenze del terminale passano cosi' come sono, un carattere per evento.
static DWORD cvt(INPUT_RECORD *r, DWORD n) {
    static u8 b[256]; static int have; DWORD k = 0; int at = 0;
    i64 m = sys3(S_READ, 0, P(b + have), n < sizeof b - have ? n : sizeof b - have); if (m <= 0) return 0; have += m;
    while (at < have && k < n) {
        int l = b[at] < 0xC2 ? 1 : b[at] < 0xE0 ? 2 : b[at] < 0xF0 ? 3 : 4; if (at + l > have || (l == 4 && k + 2 > n)) break;
        WCHAR w[2]; int c = MultiByteToWideChar(CP_UTF8, 0, (char *)b + at, l, w, 2); at += l;
        for (int i = 0; i < c; i++) { memset(&r[k], 0, sizeof *r); r[k].EventType = KEY_EVENT; KEY_EVENT_RECORD *e = &r[k++].Event.KeyEvent; e->bKeyDown = TRUE; e->wRepeatCount = 1; e->uChar.UnicodeChar = w[i]; }
    }
    memmove(b, b + at, have -= at); return k;
}
BOOL WINAPI ReadConsoleInputW(HANDLE h, PINPUT_RECORD r, DWORD n, LPDWORD g) { DWORD k = 0; *g = 0; if (!n) return TRUE; if (hpeek) { r[k++] = ipeek; hpeek = 0; } else if (cmode_in & ENABLE_VIRTUAL_TERMINAL_INPUT) while (!(k = cvt(r, n))) { KPoll p = { 0, 1, 0 }; if (sys3(S_POLL, P(&p), 1, -1) <= 0 || p.rev & ~1) return FALSE; } else if (ckey(r)) k = 1; *g = k; return k > 0; }
BOOL WINAPI ReadConsoleInputExW(HANDLE h, PINPUT_RECORD r, DWORD n, LPDWORD g, USHORT f) { KPoll p = { 0, 1, 0 }; *g = 0; if (f & 2 && !hpeek && sys3(S_POLL, P(&p), 1, 0) <= 0) return TRUE; return ReadConsoleInputW(h, r, n, g); }
BOOL WINAPI ReadConsoleInputA(HANDLE h, PINPUT_RECORD r, DWORD n, LPDWORD g) { BOOL b = ReadConsoleInputW(h, r, n, g); if (b && r->EventType == KEY_EVENT) { char c = 0; WCHAR w = r->Event.KeyEvent.uChar.UnicodeChar; if (w) WideCharToMultiByte(ccpi, 0, &w, 1, &c, 1, 0, 0); r->Event.KeyEvent.uChar.UnicodeChar = (u8)c; } return b; }
BOOL WINAPI PeekConsoleInputW(HANDLE h, PINPUT_RECORD r, DWORD n, LPDWORD g) { *g = 0; if (!hpeek) { KPoll p = { 0, 1, 0 }; if (sys3(S_POLL, P(&p), 1, 0) <= 0) return TRUE; hpeek = ckey(&ipeek); } if (hpeek && n) { *r = ipeek; *g = 1; } return TRUE; }
BOOL WINAPI PeekConsoleInputA(HANDLE h, PINPUT_RECORD r, DWORD n, LPDWORD g) { return PeekConsoleInputW(h, r, n, g); }
BOOL WINAPI WriteConsoleInputW(HANDLE h, const INPUT_RECORD *r, DWORD n, LPDWORD g) { *g = n; return TRUE; }
BOOL WINAPI WriteConsoleInputA(HANDLE h, const INPUT_RECORD *r, DWORD n, LPDWORD g) { *g = n; return TRUE; }
BOOL WINAPI WriteConsoleOutputW(HANDLE h, const CHAR_INFO *b, COORD s, COORD o, PSMALL_RECT r) { WORD old = cattr; for (int y = r->Top; y <= r->Bottom && y - r->Top + o.Y < s.Y; y++) { COORD c = { r->Left, y }; SetConsoleCursorPosition(h, c); const CHAR_INFO *l = b + (y - r->Top + o.Y) * s.X + o.X; for (int x = 0; x <= r->Right - r->Left && x + o.X < s.X; x++) { if (l[x].Attributes != cattr) SetConsoleTextAttribute(h, l[x].Attributes); cput(1, &l[x].Char.UnicodeChar, 1); } } SetConsoleTextAttribute(h, old); return TRUE; }
BOOL WINAPI ScrollConsoleScreenBufferW(HANDLE h, const SMALL_RECT *s, const SMALL_RECT *c, COORD d, const CHAR_INFO *f) { return TRUE; }
BOOL WINAPI ScrollConsoleScreenBufferA(HANDLE h, const SMALL_RECT *s, const SMALL_RECT *c, COORD d, const CHAR_INFO *f) { return TRUE; }
HANDLE WINAPI CreateConsoleScreenBuffer(DWORD a, DWORD s, const SECURITY_ATTRIBUTES *sa, DWORD f, LPVOID d) { return con_file((int)sys1(S_DUP, 1)); }
BOOL WINAPI SetConsoleActiveScreenBuffer(HANDLE h) { return TRUE; }
BOOL WINAPI ReadConsoleOutputCharacterA(HANDLE h, LPSTR b, DWORD n, COORD c, LPDWORD r) { memset(b, ' ', n); *r = n; return TRUE; }
BOOL WINAPI ReadConsoleOutputCharacterW(HANDLE h, LPWSTR b, DWORD n, COORD c, LPDWORD r) { for (DWORD i = 0; i < n; i++) b[i] = ' '; *r = n; return TRUE; }
BOOL WINAPI ReadConsoleOutputW(HANDLE h, PCHAR_INFO b, COORD s, COORD o, PSMALL_RECT r) { for (int i = 0; i < s.X * s.Y; i++) { b[i].Char.UnicodeChar = ' '; b[i].Attributes = 7; } return TRUE; }
