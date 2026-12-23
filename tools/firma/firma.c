/* Firma degli aggiornamenti di Universal OS.
 *
 * Crea la coppia di chiavi Ed25519 e firma il file aggiornamento.txt. La chiave privata resta nel file
 * scelto dall'utente, cifrata con la sua password; questo programma non usa la rete.
 *
 * File della chiave (testo): intestazione, "giri", "sale", "chiave" (seme cifrato) e "controllo" (HMAC).
 * La password diventa 64 byte con PBKDF2-HMAC-SHA512: i primi 32 cifrano il seme, gli altri lo autenticano. */
#define UNICODE
#define _UNICODE
#include "ed25519.h"
#include <windows.h>
#include <commdlg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef unsigned char u8;
BOOLEAN WINAPI SystemFunction036(PVOID, ULONG); /* RtlGenRandom */

#define CONTESTO "UniversalOS-aggiornamento-v1\n" /* lo stesso testo in kernel/src/aggiorna.rs */
#define GIRI 400000
enum { B_CREA = 10, B_FIRMA, B_COPIA, B_LINGUA, T_TITOLO, T_1, T_2, T_CHIAVE, T_NOTA, E_CHIAVE, E_P1, E_P2, T_P1, T_P2 };

static HINSTANCE ist;
static HFONT carattere, grande;
static HWND finestra;
static int en;
#define T(i, e) (en ? L##e : L##i)

static void dico(const WCHAR *t, UINT icona) { MessageBoxW(finestra, t, L"Universal OS", MB_OK | icona); }

/* ---------------- file ---------------- */

static char *leggi(const WCHAR *f, DWORD *n) {
    HANDLE h = CreateFileW(f, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE) return 0;
    DWORD z = GetFileSize(h, 0);
    char *b = z < 1 << 20 ? malloc(z + 1) : 0;
    if (b && !ReadFile(h, b, z, n, 0)) { free(b); b = 0; }
    CloseHandle(h);
    if (b) b[*n] = 0;
    return b;
}
static int scrivi(const WCHAR *f, const char *s) {
    HANDLE h = CreateFileW(f, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD k = 0, n = strlen(s);
    if (h == INVALID_HANDLE_VALUE) return 0;
    int ok = WriteFile(h, s, n, &k, 0) && k == n;
    CloseHandle(h);
    return ok;
}
static int scegli(WCHAR *f, int salva, const WCHAR *titolo, const WCHAR *filtro) {
    OPENFILENAMEW o = {sizeof o};
    o.hwndOwner = finestra; o.lpstrFile = f; o.nMaxFile = MAX_PATH; o.lpstrTitle = titolo; o.lpstrFilter = filtro;
    o.Flags = salva ? OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR : OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
    o.lpstrDefExt = salva ? L"key" : 0;
    return salva ? GetSaveFileNameW(&o) : GetOpenFileNameW(&o);
}
static void esa(char *o, const u8 *b, int n) { for (int i = 0; i < n; i++) sprintf(o + 2 * i, "%02x", b[i]); }
static int daesa(const char *s, u8 *b, int n) {
    for (int i = 0; i < n; i++) { unsigned v; if (sscanf(s + 2 * i, "%2x", &v) != 1) return 0; b[i] = v; }
    return 1;
}
/* Il valore di "nome=" in un testo a righe. */
static const char *campo(const char *t, const char *nome) {
    size_t n = strlen(nome);
    for (const char *p = t; p; p = strchr(p, '\n') ? strchr(p, '\n') + 1 : 0) if (!strncmp(p, nome, n) && p[n] == '=') return p + n + 1;
    return 0;
}

/* ---------------- cifratura della chiave ---------------- */

static void hmac(u8 out[64], const u8 *k, size_t nk, const void *a, size_t na, const void *b, size_t nb) {
    u8 kk[128] = {0}, p[128];
    Sha512 s;
    if (nk > 128) { sha512_init(&s); sha512_add(&s, k, nk); sha512_end(&s, kk); } else memcpy(kk, k, nk);
    for (int i = 0; i < 128; i++) p[i] = kk[i] ^ 0x36;
    sha512_init(&s); sha512_add(&s, p, 128); sha512_add(&s, a, na); sha512_add(&s, b, nb); sha512_end(&s, out);
    for (int i = 0; i < 128; i++) p[i] = kk[i] ^ 0x5c;
    sha512_init(&s); sha512_add(&s, p, 128); sha512_add(&s, out, 64); sha512_end(&s, out);
    SecureZeroMemory(kk, 128);
}
static void deriva(u8 out[64], const char *pw, const u8 sale[16], int giri) {
    u8 u[64];
    size_t n = strlen(pw);
    hmac(u, (const u8 *)pw, n, sale, 16, "\0\0\0\1", 4);
    memcpy(out, u, 64);
    for (int g = 1; g < giri; g++) { hmac(u, (const u8 *)pw, n, u, 64, "", 0); for (int i = 0; i < 64; i++) out[i] ^= u[i]; }
}

/* ---------------- richiesta della password ---------------- */

static char password[512];
static int due, esito;

static LRESULT CALLBACK proc_pw(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_CLOSE) { esito = 0; DestroyWindow(h); return 0; }
    if (m == WM_COMMAND && LOWORD(w) == IDCANCEL) { esito = 0; DestroyWindow(h); return 0; }
    if (m == WM_COMMAND && LOWORD(w) == IDOK) {
        WCHAR a[128], b[128];
        int n = GetDlgItemTextW(h, E_P1, a, 128);
        if (due) {
            GetDlgItemTextW(h, E_P2, b, 128);
            if (n < 10) { MessageBoxW(h, T("Usa almeno 10 caratteri: meglio alcune parole a caso.", "Use at least 10 characters: a few random words work best."), L"Universal OS", MB_ICONWARNING); return 0; }
            if (wcscmp(a, b)) { MessageBoxW(h, T("Le due password sono diverse.", "The two passwords are different."), L"Universal OS", MB_ICONWARNING); return 0; }
        }
        WideCharToMultiByte(CP_UTF8, 0, a, -1, password, sizeof password, 0, 0);
        SecureZeroMemory(a, sizeof a); SecureZeroMemory(b, sizeof b);
        esito = 1;
        DestroyWindow(h);
        return 0;
    }
    if (m == WM_CTLCOLORSTATIC) { SetBkMode((HDC)w, TRANSPARENT); return (LRESULT)GetSysColorBrush(COLOR_WINDOW); }
    return DefWindowProcW(h, m, w, l);
}
static HWND ctl(HWND p, const WCHAR *c, const WCHAR *t, DWORD st, int x, int y, int w, int h, int id) {
    HWND k = CreateWindowExW(!wcscmp(c, L"EDIT") ? WS_EX_CLIENTEDGE : 0, c, t, WS_CHILD | WS_VISIBLE | st, x, y, w, h, p, (HMENU)(INT_PTR)id, ist, 0);
    SendMessageW(k, WM_SETFONT, (WPARAM)carattere, 1);
    return k;
}
static int chiedi_password(int nuova) {
    RECT r = {0, 0, 400, nuova ? 190 : 130};
    due = nuova; esito = 0;
    AdjustWindowRect(&r, WS_CAPTION | WS_SYSMENU | WS_POPUP, 0);
    RECT f;
    GetWindowRect(finestra, &f);
    HWND h = CreateWindowExW(0, L"FirmaPassword", nuova ? T("Scegli una password", "Choose a password") : T("Password della chiave", "Key password"), WS_CAPTION | WS_SYSMENU | WS_POPUP | WS_VISIBLE,
                             f.left + 60, f.top + 90, r.right - r.left, r.bottom - r.top, finestra, 0, ist, 0);
    ctl(h, L"STATIC", nuova ? T("Protegge il file della chiave. Non si può recuperare: scrivila in un posto sicuro.", "It protects the key file. It cannot be recovered: write it down in a safe place.") : T("Password scelta quando hai creato la chiave:", "The password you chose when you created the key:"), 0, 20, 14, 360, 38, T_P1);
    HWND e = ctl(h, L"EDIT", L"", ES_PASSWORD | ES_AUTOHSCROLL | WS_TABSTOP, 20, 54, 360, 26, E_P1);
    if (nuova) {
        ctl(h, L"STATIC", T("Ripetila:", "Type it again:"), 0, 20, 88, 360, 18, T_P2);
        ctl(h, L"EDIT", L"", ES_PASSWORD | ES_AUTOHSCROLL | WS_TABSTOP, 20, 108, 360, 26, E_P2);
    }
    int y = nuova ? 148 : 92;
    ctl(h, L"BUTTON", L"OK", BS_DEFPUSHBUTTON | WS_TABSTOP, 190, y, 90, 28, IDOK);
    ctl(h, L"BUTTON", T("Annulla", "Cancel"), WS_TABSTOP, 290, y, 90, 28, IDCANCEL);
    EnableWindow(finestra, FALSE);
    SetFocus(e);
    MSG m;
    while (IsWindow(h) && GetMessageW(&m, 0, 0, 0) > 0) if (!IsDialogMessageW(h, &m)) { TranslateMessage(&m); DispatchMessageW(&m); }
    EnableWindow(finestra, TRUE);
    SetForegroundWindow(finestra);
    return esito;
}

/* ---------------- le due operazioni ---------------- */

static void crea(void) {
    WCHAR f[MAX_PATH] = L"chiave-privata-universal-os.key";
    if (!chiedi_password(1)) return;
    if (!scegli(f, 1, T("Dove salvo la chiave privata?", "Where should the private key be saved?"), L"Key (*.key)\0*.key\0")) { SecureZeroMemory(password, sizeof password); return; }
    u8 seme[32], sale[16], k[64], mac[64], pub[32], cif[32];
    if (!SystemFunction036(seme, 32) || !SystemFunction036(sale, 16)) { dico(T("Windows non ha dato numeri casuali: non creo la chiave.", "Windows gave no random numbers: no key was created."), MB_ICONERROR); return; }
    HCURSOR c = SetCursor(LoadCursor(0, IDC_WAIT));
    deriva(k, password, sale, GIRI);
    SetCursor(c);
    ed25519_pubblica(pub, seme);
    for (int i = 0; i < 32; i++) cif[i] = seme[i] ^ k[i];
    hmac(mac, k + 32, 32, sale, 16, cif, 32);
    char a[33], b[65], d[129], e[65], t[700];
    esa(a, sale, 16); esa(b, cif, 32); esa(d, mac, 64); esa(e, pub, 32);
    sprintf(t, "CHIAVE PRIVATA DI UNIVERSAL OS - PRIVATE KEY - NON CONDIVIDERE / DO NOT SHARE\r\ngiri=%d\r\nsale=%s\r\nchiave=%s\r\ncontrollo=%s\r\npubblica=%s\r\n", GIRI, a, b, d, e);
    int ok = scrivi(f, t);
    SecureZeroMemory(seme, 32); SecureZeroMemory(k, 64); SecureZeroMemory(password, sizeof password);
    if (!ok) { dico(T("Non riesco a scrivere il file della chiave.", "The key file could not be written."), MB_ICONERROR); return; }
    SetDlgItemTextA(finestra, E_CHIAVE, e);
    EnableWindow(GetDlgItem(finestra, B_COPIA), TRUE);
    dico(T("Chiave creata.\n\n1. Fai una copia del file .key su una chiavetta USB e tienila da parte.\n2. Premi Copia e manda in chat solo la chiave pubblica.\n\nIl file .key e la password non vanno dati a nessuno.",
           "Key created.\n\n1. Copy the .key file to a USB stick and keep it safe.\n2. Press Copy and send only the public key in the chat.\n\nNever give the .key file or the password to anyone."), MB_ICONINFORMATION);
}

static void firma(void) {
    WCHAR m[MAX_PATH] = L"aggiornamento.txt", f[MAX_PATH] = L"";
    if (!scegli(m, 0, T("File da firmare: aggiornamento.txt", "File to sign: aggiornamento.txt"), L"aggiornamento.txt\0*.txt\0")) return;
    DWORD n = 0, nk = 0;
    char *t = leggi(m, &n);
    if (!t || strncmp(t, "UniversalOS aggiornamento 1\n", 28)) { free(t); dico(T("Questo non è un file di aggiornamento di Universal OS.", "This is not a Universal OS update file."), MB_ICONERROR); return; }
    if (!scegli(f, 0, T("La tua chiave privata (.key)", "Your private key (.key)"), L"Key (*.key)\0*.key\0")) { free(t); return; }
    char *k = leggi(f, &nk);
    const char *g = k ? campo(k, "giri") : 0, *s = k ? campo(k, "sale") : 0, *c = k ? campo(k, "chiave") : 0, *o = k ? campo(k, "controllo") : 0;
    u8 sale[16], cif[32], mac[64], d[64], prova[64], seme[32], sig[64], pub[32];
    int giri = g ? atoi(g) : 0;
    if (!s || !c || !o || giri < 1000 || giri > 10000000 || !daesa(s, sale, 16) || !daesa(c, cif, 32) || !daesa(o, mac, 64)) { free(t); free(k); dico(T("Questo file non contiene una chiave.", "This file does not contain a key."), MB_ICONERROR); return; }
    free(k);
    /* Si firma solo cio' che si e' visto. */
    WCHAR *testo = malloc((n + 200) * sizeof *testo);
    int q = wsprintfW(testo, L"%s\n\n", T("Stai per firmare questo aggiornamento:", "You are about to sign this update:"));
    q += MultiByteToWideChar(CP_UTF8, 0, t, n > 1500 ? 1500 : n, testo + q, 1500);
    testo[q] = 0;
    int si = MessageBoxW(finestra, testo, L"Universal OS", MB_OKCANCEL | MB_ICONQUESTION) == IDOK;
    free(testo);
    if (!si || !chiedi_password(0)) { free(t); return; }
    HCURSOR cu = SetCursor(LoadCursor(0, IDC_WAIT));
    deriva(d, password, sale, giri);
    SetCursor(cu);
    SecureZeroMemory(password, sizeof password);
    hmac(prova, d + 32, 32, sale, 16, cif, 32);
    u8 diverso = 0;
    for (int i = 0; i < 64; i++) diverso |= prova[i] ^ mac[i];
    if (diverso) { SecureZeroMemory(d, 64); free(t); dico(T("Password sbagliata, oppure il file della chiave è rovinato.", "Wrong password, or the key file is damaged."), MB_ICONERROR); return; }
    for (int i = 0; i < 32; i++) seme[i] = cif[i] ^ d[i];
    size_t nc = strlen(CONTESTO);
    u8 *tutto = malloc(nc + n);
    memcpy(tutto, CONTESTO, nc); memcpy(tutto + nc, t, n);
    ed25519_firma(sig, tutto, nc + n, seme);
    ed25519_pubblica(pub, seme);
    SecureZeroMemory(seme, 32); SecureZeroMemory(d, 64);
    free(tutto); free(t);
    char e[131], p[65];
    esa(e, sig, 64); esa(p, pub, 32);
    strcat(e, "\n");
    SetDlgItemTextA(finestra, E_CHIAVE, p);
    EnableWindow(GetDlgItem(finestra, B_COPIA), TRUE);
    WCHAR *pt = wcsrchr(m, '.');
    wcscpy(pt ? pt : m + wcslen(m), L".firma");
    if (!scrivi(m, e)) { dico(T("Non riesco a scrivere il file della firma.", "The signature file could not be written."), MB_ICONERROR); return; }
    WCHAR fine[MAX_PATH + 200];
    wsprintfW(fine, T("Firmato. Manda in chat questo file:\n\n%s", "Signed. Send this file in the chat:\n\n%s"), m);
    dico(fine, MB_ICONINFORMATION);
}

/* ---------------- finestra ---------------- */

static void testi(void) {
    SetWindowTextW(finestra, T("Firma degli aggiornamenti", "Update signing"));
    SetDlgItemTextW(finestra, T_TITOLO, T("Firma degli aggiornamenti di Universal OS", "Universal OS update signing"));
    SetDlgItemTextW(finestra, T_1, T("1. Una volta sola: crea le tue chiavi. La privata resta a te, la pubblica va nel sistema.", "1. Just once: create your keys. The private one stays with you, the public one goes into the system."));
    SetDlgItemTextW(finestra, B_CREA, T("Crea le chiavi...", "Create the keys..."));
    SetDlgItemTextW(finestra, T_2, T("2. A ogni versione: scegli il file aggiornamento.txt e firmalo.", "2. For every release: choose the aggiornamento.txt file and sign it."));
    SetDlgItemTextW(finestra, B_FIRMA, T("Firma un aggiornamento...", "Sign an update..."));
    SetDlgItemTextW(finestra, T_CHIAVE, T("Chiave pubblica (questa si può condividere):", "Public key (this one can be shared):"));
    SetDlgItemTextW(finestra, B_COPIA, T("Copia", "Copy"));
    SetDlgItemTextW(finestra, B_LINGUA, en ? L"Italiano" : L"English");
    SetDlgItemTextW(finestra, T_NOTA, T("Questo programma non usa Internet e non manda niente a nessuno.", "This program does not use the Internet and sends nothing to anyone."));
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_COMMAND:
        switch (LOWORD(w)) {
        case B_CREA: crea(); break;
        case B_FIRMA: firma(); break;
        case B_LINGUA: en = !en; testi(); break;
        case B_COPIA:
            SendDlgItemMessageW(h, E_CHIAVE, EM_SETSEL, 0, -1);
            SendDlgItemMessageW(h, E_CHIAVE, WM_COPY, 0, 0);
            break;
        }
        return 0;
    case WM_CTLCOLORSTATIC: SetBkMode((HDC)w, TRANSPARENT); return (LRESULT)GetSysColorBrush(COLOR_WINDOW);
    case WM_DESTROY: PostQuitMessage(0); return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

int WINAPI WinMain(HINSTANCE i, HINSTANCE p, LPSTR c, int mostra) {
    ist = i;
    en = PRIMARYLANGID(GetUserDefaultUILanguage()) != LANG_ITALIAN;
    carattere = CreateFontW(-14, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, L"Segoe UI");
    grande = CreateFontW(-22, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, L"Segoe UI");
    WNDCLASSW k = {0, proc, 0, 0, i, 0, LoadCursor(0, IDC_ARROW), GetSysColorBrush(COLOR_WINDOW), 0, L"Firma"};
    RegisterClassW(&k);
    k.lpfnWndProc = proc_pw; k.lpszClassName = L"FirmaPassword";
    RegisterClassW(&k);
    RECT r = {0, 0, 600, 350};
    DWORD st = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    AdjustWindowRect(&r, st, 0);
    finestra = CreateWindowW(L"Firma", L"", st, CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, 0, 0, i, 0);
    SendMessageW(ctl(finestra, L"STATIC", L"", 0, 24, 18, 450, 32, T_TITOLO), WM_SETFONT, (WPARAM)grande, 1);
    ctl(finestra, L"BUTTON", L"", WS_TABSTOP, 490, 20, 86, 28, B_LINGUA);
    ctl(finestra, L"STATIC", L"", 0, 24, 66, 552, 20, T_1);
    ctl(finestra, L"BUTTON", L"", WS_TABSTOP, 24, 92, 230, 34, B_CREA);
    ctl(finestra, L"STATIC", L"", 0, 24, 148, 552, 20, T_2);
    ctl(finestra, L"BUTTON", L"", WS_TABSTOP, 24, 174, 230, 34, B_FIRMA);
    ctl(finestra, L"STATIC", L"", 0, 24, 234, 552, 20, T_CHIAVE);
    ctl(finestra, L"EDIT", L"", ES_READONLY | ES_AUTOHSCROLL | WS_TABSTOP, 24, 258, 460, 26, E_CHIAVE);
    ctl(finestra, L"BUTTON", L"", WS_TABSTOP | WS_DISABLED, 492, 257, 84, 28, B_COPIA);
    ctl(finestra, L"STATIC", L"", 0, 24, 308, 552, 20, T_NOTA);
    testi();
    ShowWindow(finestra, mostra);
    MSG m;
    while (GetMessageW(&m, 0, 0, 0) > 0) if (!IsDialogMessageW(finestra, &m)) { TranslateMessage(&m); DispatchMessageW(&m); }
    return 0;
}
