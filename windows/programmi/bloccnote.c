// Blocco note di Wolmuti OS: editor di testo semplice, in italiano o in inglese secondo il sistema.
// E' un normale programma Windows: funziona anche su Windows.
#include <windows.h>
#include <commdlg.h>
#include <shellapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

enum { M_NEW = 1, M_OPEN, M_SAVE, M_SAVEAS, M_EXIT, M_UNDO, M_CUT, M_COPY, M_PASTE, M_DEL, M_ALL, M_FIND, M_NEXT, M_REPL, M_DATE, M_WRAP, M_FONT, M_ABOUT, M_EDIT };
enum { ANSI, UTF8, UTF8_BOM, UTF16 };

static HINSTANCE inst;
static HWND win, edit, find_box;
static HFONT font;
static LOGFONTW look = { .lfHeight = -15, .lfCharSet = DEFAULT_CHARSET, .lfPitchAndFamily = FIXED_PITCH | FF_MODERN, .lfFaceName = L"Consolas" };
static WCHAR path[MAX_PATH];
static int wrap = 1, lingua, encoding = UTF8;   // lingua: 0 italiano, 1 inglese, 2 francese, 3 portoghese, 4 spagnolo
static FINDREPLACEW fr;
static WCHAR find_text[200], repl_text[200];
static UINT find_msg;

#define T(it, en) testo(L##it, L##en)
static const WCHAR *testo(const WCHAR *it, const WCHAR *en) {
    static const WCHAR *const t[][4] = {
#define V(e, f, p, s) { L##e, L##f, L##p, L##s },
#define LINGUE_BLOCCO
#include "../out/lingue_c.h"
    };
    if (lingua < 2) return lingua ? en : it;
    for (int i = 0; i < sizeof t / sizeof *t; i++) if (!lstrcmpW(t[i][0], en)) return t[i][lingua - 1];
    return en;
}

static const WCHAR *name(void) {
    const WCHAR *s = wcsrchr(path, L'\\');
    return !*path ? T("Senza titolo", "Untitled") : s ? s + 1 : path;
}

static void title(void) {
    WCHAR b[MAX_PATH + 40];
    swprintf(b, MAX_PATH + 40, L"%ls%ls - %ls", SendMessageW(edit, EM_GETMODIFY, 0, 0) ? L"*" : L"", name(), T("Blocco note", "Notepad"));
    SetWindowTextW(win, b);
}

static void error(const WCHAR *what, const WCHAR *file) {
    WCHAR b[MAX_PATH + 200];
    swprintf(b, MAX_PATH + 200, L"%ls\n%ls", what, file);
    MessageBoxW(win, b, T("Blocco note", "Notepad"), MB_ICONERROR);
}

static void new_edit(void) {
    int len = edit ? GetWindowTextLengthW(edit) : 0;
    WCHAR *t = calloc(len + 1, sizeof *t);
    BOOL changed = edit && SendMessageW(edit, EM_GETMODIFY, 0, 0);
    if (edit) {
        GetWindowTextW(edit, t, len + 1);
        DestroyWindow(edit);
    }
    DWORD st = WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL | ES_WANTRETURN;
    edit = CreateWindowExW(0, L"EDIT", L"", wrap ? st : st | WS_HSCROLL | ES_AUTOHSCROLL, 0, 0, 0, 0, win, (HMENU)M_EDIT, inst, 0);
    SendMessageW(edit, EM_SETLIMITTEXT, 0x7FFFFFFE, 0);
    SendMessageW(edit, WM_SETFONT, (WPARAM)font, 0);
    SendMessageW(edit, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, MAKELPARAM(6, 6));
    SetWindowTextW(edit, t);
    SendMessageW(edit, EM_SETMODIFY, changed, 0);
    free(t);
    RECT r;
    GetClientRect(win, &r);
    MoveWindow(edit, 0, 0, r.right, r.bottom, TRUE);
    SetFocus(edit);
}

// Il controllo di testo vuole righe che finiscono con \r\n.
static WCHAR *with_crlf(const WCHAR *s, size_t n) {
    WCHAR *o = malloc((n * 2 + 1) * sizeof *o), *p = o;
    for (size_t i = 0; i < n; i++) {
        if (s[i] == L'\r' && i + 1 < n && s[i + 1] == L'\n') continue;
        if (s[i] == L'\n' || s[i] == L'\r') *p++ = L'\r', *p++ = L'\n';
        else *p++ = s[i] ? s[i] : L' ';
    }
    *p = 0;
    return o;
}

static BOOL load(const WCHAR *file) {
    HANDLE h = CreateFileW(file, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE) {
        error(T("Non riesco ad aprire il file:", "The file cannot be opened:"), file);
        return FALSE;
    }
    DWORD size = GetFileSize(h, 0), got = 0;
    if (size > 64 << 20) {
        CloseHandle(h);
        error(T("Il file è troppo grande (più di 64 MB):", "The file is too large (over 64 MB):"), file);
        return FALSE;
    }
    BYTE *b = calloc(size + 2, 1);
    BOOL ok = ReadFile(h, b, size, &got, 0);
    CloseHandle(h);
    if (!ok) {
        free(b);
        error(T("Non riesco a leggere il file:", "The file cannot be read:"), file);
        return FALSE;
    }
    WCHAR *w;
    int n;
    if (got >= 2 && b[0] == 0xFF && b[1] == 0xFE) {
        encoding = UTF16;
        n = got / 2 - 1;
        w = malloc((n + 1) * sizeof *w);
        memcpy(w, b + 2, n * 2);
    } else {
        int skip = got >= 3 && !memcmp(b, "\xEF\xBB\xBF", 3) ? 3 : 0;
        encoding = skip ? UTF8_BOM : UTF8;
        UINT cp = CP_UTF8;
        n = MultiByteToWideChar(cp, MB_ERR_INVALID_CHARS, (char *)b + skip, got - skip, 0, 0);
        if (!n && got > (DWORD)skip) {
            encoding = ANSI;
            cp = CP_ACP;
            n = MultiByteToWideChar(cp, 0, (char *)b, got, 0, 0);
        }
        w = malloc((n + 1) * sizeof *w);
        MultiByteToWideChar(cp, 0, (char *)b + skip, got - skip, w, n);
    }
    WCHAR *t = with_crlf(w, n);
    SetWindowTextW(edit, t);
    SendMessageW(edit, EM_SETMODIFY, FALSE, 0);
    SendMessageW(edit, EM_EMPTYUNDOBUFFER, 0, 0);
    free(t);
    free(w);
    free(b);
    lstrcpynW(path, file, MAX_PATH);
    title();
    return TRUE;
}

static BOOL store(const WCHAR *file) {
    int n = GetWindowTextLengthW(edit);
    WCHAR *w = malloc((n + 1) * sizeof *w);
    n = GetWindowTextW(edit, w, n + 1);
    BOOL lost = FALSE;
    if (encoding == ANSI) {
        // Un carattere che il vecchio formato non conosce andrebbe perso: si passa a UTF-8.
        WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, w, n, 0, 0, 0, &lost);
        if (lost) encoding = UTF8;
    }
    BYTE *b;
    int len, skip = encoding == UTF8_BOM ? 3 : encoding == UTF16 ? 2 : 0;
    if (encoding == UTF16) {
        len = n * 2 + 2;
        b = malloc(len);
        memcpy(b, "\xFF\xFE", 2);
        memcpy(b + 2, w, n * 2);
    } else {
        UINT cp = encoding == ANSI ? CP_ACP : CP_UTF8;
        len = (n ? WideCharToMultiByte(cp, 0, w, n, 0, 0, 0, 0) : 0) + skip;
        b = malloc(len + 1);
        memcpy(b, "\xEF\xBB\xBF", skip);
        if (n) WideCharToMultiByte(cp, 0, w, n, (char *)b + skip, len - skip, 0, 0);
    }
    free(w);
    // Prima un file accanto, poi lo scambio: se manca lo spazio il vecchio testo resta intero.
    WCHAR tmp[MAX_PATH + 8];
    swprintf(tmp, MAX_PATH + 8, L"%ls.~tmp", file);
    HANDLE h = CreateFileW(tmp, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD put = 0;
    BOOL ok = h != INVALID_HANDLE_VALUE && WriteFile(h, b, len, &put, 0) && put == (DWORD)len;
    if (h != INVALID_HANDLE_VALUE) ok = CloseHandle(h) && ok;
    ok = ok && MoveFileExW(tmp, file, MOVEFILE_REPLACE_EXISTING);
    free(b);
    if (!ok) {
        DeleteFileW(tmp);
        error(T("Non riesco a salvare il file:", "The file cannot be saved:"), file);
        return FALSE;
    }
    SendMessageW(edit, EM_SETMODIFY, FALSE, 0);
    if (file != path) lstrcpynW(path, file, MAX_PATH);
    title();
    return TRUE;
}

static BOOL ask_file(BOOL save, WCHAR *out) {
    OPENFILENAMEW o = { .lStructSize = sizeof o, .hwndOwner = win, .lpstrFile = out, .nMaxFile = MAX_PATH };
    static const WCHAR *const filtri[] = { L"File di testo (*.txt)\0*.txt\0Tutti i file\0*.*\0", L"Text files (*.txt)\0*.txt\0All files\0*.*\0", L"Fichiers texte (*.txt)\0*.txt\0Tous les fichiers\0*.*\0",
        L"Ficheiros de texto (*.txt)\0*.txt\0Todos os ficheiros\0*.*\0", L"Archivos de texto (*.txt)\0*.txt\0Todos los archivos\0*.*\0" };
    o.lpstrFilter = filtri[lingua];
    o.lpstrDefExt = L"txt";
    o.Flags = OFN_EXPLORER | OFN_HIDEREADONLY | (save ? OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST : OFN_FILEMUSTEXIST);
    if (save && !*out) lstrcpyW(out, T("Senza titolo.txt", "Untitled.txt"));
    return save ? GetSaveFileNameW(&o) : GetOpenFileNameW(&o);
}

static BOOL save(BOOL as) {
    WCHAR f[MAX_PATH];
    if (!as && *path) return store(path);
    lstrcpyW(f, path);
    return ask_file(TRUE, f) && store(f);
}

// Vero se si puo' lasciare il testo attuale.
static BOOL may_leave(void) {
    if (!SendMessageW(edit, EM_GETMODIFY, 0, 0)) return TRUE;
    WCHAR b[MAX_PATH + 80];
    swprintf(b, MAX_PATH + 80, T("Vuoi salvare le modifiche a %ls?", "Do you want to save the changes to %ls?"), name());
    int r = MessageBoxW(win, b, T("Blocco note", "Notepad"), MB_YESNOCANCEL | MB_ICONQUESTION);
    return r == IDNO || (r == IDYES && save(FALSE));
}

static BOOL same(const WCHAR *a, const WCHAR *b, int n, BOOL exact) {
    return CompareStringW(LOCALE_USER_DEFAULT, exact ? 0 : NORM_IGNORECASE, a, n, b, n) == CSTR_EQUAL;
}

// Cerca dopo (o prima) della selezione e seleziona cio' che trova.
static BOOL find_next(BOOL quiet) {
    int n = lstrlenW(find_text), len = GetWindowTextLengthW(edit);
    if (!n) return FALSE;
    WCHAR *t = malloc((len + 1) * sizeof *t);
    len = GetWindowTextW(edit, t, len + 1);
    DWORD a, b;
    SendMessageW(edit, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    BOOL exact = !!(fr.Flags & FR_MATCHCASE), whole = !!(fr.Flags & FR_WHOLEWORD), found = FALSE;
    int step = fr.Flags & FR_DOWN ? 1 : -1;
    for (int i = step > 0 ? (int)b : (int)a - 1; i >= 0 && i + n <= len; i += step) {
        if (!same(t + i, find_text, n, exact)) continue;
        if (whole && ((i && IsCharAlphaNumericW(t[i - 1])) || (i + n < len && IsCharAlphaNumericW(t[i + n])))) continue;
        SendMessageW(edit, EM_SETSEL, i, i + n);
        SendMessageW(edit, EM_SCROLLCARET, 0, 0);
        found = TRUE;
        break;
    }
    free(t);
    if (!found && !quiet) MessageBoxW(find_box ? find_box : win, T("Non trovo altro.", "Nothing more found."), T("Blocco note", "Notepad"), MB_ICONINFORMATION);
    return found;
}

static BOOL replace_one(void) {
    DWORD a, b;
    SendMessageW(edit, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    int n = lstrlenW(find_text);
    if (!n || (int)(b - a) != n) return FALSE;
    int len = GetWindowTextLengthW(edit);
    WCHAR *t = malloc((len + 1) * sizeof *t);
    GetWindowTextW(edit, t, len + 1);
    BOOL ok = same(t + a, find_text, n, !!(fr.Flags & FR_MATCHCASE));
    free(t);
    if (ok) SendMessageW(edit, EM_REPLACESEL, TRUE, (LPARAM)repl_text);
    return ok;
}

static void replace_all(void) {
    int n = 0;
    fr.Flags |= FR_DOWN;
    SendMessageW(edit, WM_SETREDRAW, FALSE, 0);
    SendMessageW(edit, EM_SETSEL, 0, 0);
    while (find_next(TRUE) && replace_one()) n++;
    SendMessageW(edit, WM_SETREDRAW, TRUE, 0);
    InvalidateRect(edit, 0, TRUE);
    WCHAR b[80];
    swprintf(b, 80, T("Sostituzioni fatte: %d", "Replacements made: %d"), n);
    MessageBoxW(find_box ? find_box : win, b, T("Blocco note", "Notepad"), MB_ICONINFORMATION);
}

static void open_find(BOOL replace) {
    if (find_box) {
        SetFocus(find_box);
        return;
    }
    DWORD keep = fr.Flags & (FR_MATCHCASE | FR_WHOLEWORD);
    fr = (FINDREPLACEW) { .lStructSize = sizeof fr, .hwndOwner = win, .lpstrFindWhat = find_text, .wFindWhatLen = 200, .lpstrReplaceWith = repl_text, .wReplaceWithLen = 200 };
    fr.Flags = FR_DOWN | keep;
    find_box = replace ? ReplaceTextW(&fr) : FindTextW(&fr);
}

static HMENU build_menu(void) {
    HMENU m = CreateMenu(), f = CreatePopupMenu(), e = CreatePopupMenu(), v = CreatePopupMenu(), h = CreatePopupMenu();
    AppendMenuW(f, 0, M_NEW, T("&Nuovo\tCtrl+N", "&New\tCtrl+N"));
    AppendMenuW(f, 0, M_OPEN, T("&Apri...\tCtrl+O", "&Open...\tCtrl+O"));
    AppendMenuW(f, 0, M_SAVE, T("&Salva\tCtrl+S", "&Save\tCtrl+S"));
    AppendMenuW(f, 0, M_SAVEAS, T("Salva &con nome...\tCtrl+Maiusc+S", "Save &as...\tCtrl+Shift+S"));
    AppendMenuW(f, MF_SEPARATOR, 0, 0);
    AppendMenuW(f, 0, M_EXIT, T("&Esci", "E&xit"));
    AppendMenuW(e, 0, M_UNDO, T("&Annulla\tCtrl+Z", "&Undo\tCtrl+Z"));
    AppendMenuW(e, MF_SEPARATOR, 0, 0);
    AppendMenuW(e, 0, M_CUT, T("&Taglia\tCtrl+X", "Cu&t\tCtrl+X"));
    AppendMenuW(e, 0, M_COPY, T("&Copia\tCtrl+C", "&Copy\tCtrl+C"));
    AppendMenuW(e, 0, M_PASTE, T("&Incolla\tCtrl+V", "&Paste\tCtrl+V"));
    AppendMenuW(e, 0, M_DEL, T("&Elimina\tCanc", "&Delete\tDel"));
    AppendMenuW(e, MF_SEPARATOR, 0, 0);
    AppendMenuW(e, 0, M_FIND, T("T&rova...\tCtrl+F", "&Find...\tCtrl+F"));
    AppendMenuW(e, 0, M_NEXT, T("Trova &successivo\tF3", "Find &next\tF3"));
    AppendMenuW(e, 0, M_REPL, T("S&ostituisci...\tCtrl+H", "&Replace...\tCtrl+H"));
    AppendMenuW(e, MF_SEPARATOR, 0, 0);
    AppendMenuW(e, 0, M_ALL, T("Seleziona t&utto\tCtrl+A", "Select &all\tCtrl+A"));
    AppendMenuW(e, 0, M_DATE, T("&Data e ora\tF5", "Time/&date\tF5"));
    AppendMenuW(v, wrap ? MF_CHECKED : 0, M_WRAP, T("&A capo automatico", "&Word wrap"));
    AppendMenuW(v, 0, M_FONT, T("&Carattere...", "&Font..."));
    AppendMenuW(h, 0, M_ABOUT, T("&Informazioni", "&About"));
    AppendMenuW(m, MF_POPUP, (UINT_PTR)f, T("&File", "&File"));
    AppendMenuW(m, MF_POPUP, (UINT_PTR)e, T("&Modifica", "&Edit"));
    AppendMenuW(m, MF_POPUP, (UINT_PTR)v, T("F&ormato", "F&ormat"));
    AppendMenuW(m, MF_POPUP, (UINT_PTR)h, T("&Aiuto", "&Help"));
    return m;
}

static void command(int id) {
    switch (id) {
    case M_NEW:
        if (!may_leave()) break;
        SetWindowTextW(edit, L"");
        SendMessageW(edit, EM_SETMODIFY, FALSE, 0);
        *path = 0;
        encoding = UTF8;
        title();
        break;
    case M_OPEN: {
        WCHAR f[MAX_PATH] = L"";
        if (may_leave() && ask_file(FALSE, f)) load(f);
        break;
    }
    case M_SAVE: save(FALSE); break;
    case M_SAVEAS: save(TRUE); break;
    case M_EXIT: SendMessageW(win, WM_CLOSE, 0, 0); break;
    case M_UNDO: SendMessageW(edit, EM_UNDO, 0, 0); break;
    case M_CUT: SendMessageW(edit, WM_CUT, 0, 0); break;
    case M_COPY: SendMessageW(edit, WM_COPY, 0, 0); break;
    case M_PASTE: SendMessageW(edit, WM_PASTE, 0, 0); break;
    case M_DEL: SendMessageW(edit, WM_CLEAR, 0, 0); break;
    case M_ALL: SendMessageW(edit, EM_SETSEL, 0, -1); break;
    case M_FIND: open_find(FALSE); break;
    case M_REPL: open_find(TRUE); break;
    case M_NEXT:
        if (*find_text) find_next(FALSE);
        else open_find(FALSE);
        break;
    case M_DATE: {
        SYSTEMTIME t;
        WCHAR b[40];
        GetLocalTime(&t);
        swprintf(b, 40, L"%02d:%02d %02d/%02d/%04d", t.wHour, t.wMinute, t.wDay, t.wMonth, t.wYear);
        SendMessageW(edit, EM_REPLACESEL, TRUE, (LPARAM)b);
        break;
    }
    case M_WRAP:
        wrap = !wrap;
        CheckMenuItem(GetMenu(win), M_WRAP, wrap ? MF_CHECKED : MF_UNCHECKED);
        new_edit();
        break;
    case M_FONT: {
        CHOOSEFONTW c = { .lStructSize = sizeof c, .hwndOwner = win, .lpLogFont = &look, .Flags = CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT };
        if (!ChooseFontW(&c)) break;
        HFONT old = font;
        font = CreateFontIndirectW(&look);
        SendMessageW(edit, WM_SETFONT, (WPARAM)font, TRUE);
        DeleteObject(old);
        break;
    }
    case M_ABOUT: MessageBoxW(win, T("Blocco note di Wolmuti OS", "Wolmuti OS Notepad"), T("Informazioni", "About"), MB_ICONINFORMATION); break;
    }
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM a, LPARAM l) {
    if (m == find_msg && find_msg) {
        if (fr.Flags & FR_DIALOGTERM) find_box = 0;
        else if (fr.Flags & FR_FINDNEXT) find_next(FALSE);
        else if (fr.Flags & FR_REPLACE) replace_one(), find_next(FALSE);
        else if (fr.Flags & FR_REPLACEALL) replace_all();
        return 0;
    }
    switch (m) {
    case WM_CREATE:
        win = h;
        new_edit();
        DragAcceptFiles(h, TRUE);
        return 0;
    case WM_SIZE: MoveWindow(edit, 0, 0, LOWORD(l), HIWORD(l), TRUE); return 0;
    case WM_SETFOCUS: SetFocus(edit); return 0;
    case WM_COMMAND:
        if (LOWORD(a) == M_EDIT && l) {
            if (HIWORD(a) == EN_CHANGE || HIWORD(a) == EN_UPDATE) title();
        } else command(LOWORD(a));
        return 0;
    case WM_DROPFILES: {
        WCHAR f[MAX_PATH];
        DragQueryFileW((HDROP)a, 0, f, MAX_PATH);
        DragFinish((HDROP)a);
        if (may_leave()) load(f);
        return 0;
    }
    case WM_CLOSE:
        if (may_leave()) DestroyWindow(h);
        return 0;
    case WM_QUERYENDSESSION: return may_leave();
    case WM_DESTROY: PostQuitMessage(0); return 0;
    }
    return DefWindowProcW(h, m, a, l);
}

int WINAPI wWinMain(HINSTANCE i, HINSTANCE prev, LPWSTR cmd, int show) {
    inst = i;
    int l = PRIMARYLANGID(GetUserDefaultUILanguage());
    lingua = l == LANG_ITALIAN ? 0 : l == LANG_FRENCH ? 2 : l == LANG_PORTUGUESE ? 3 : l == LANG_SPANISH ? 4 : 1;
    find_msg = RegisterWindowMessageW(FINDMSGSTRINGW);
    font = CreateFontIndirectW(&look);
    WNDCLASSW c = { .lpfnWndProc = proc, .hInstance = i, .hIcon = LoadIconW(i, MAKEINTRESOURCEW(1)), .hCursor = LoadCursorW(0, IDC_ARROW), .hbrBackground = (HBRUSH)(COLOR_WINDOW + 1), .lpszClassName = L"UniversalOSBloccoNote" };
    RegisterClassW(&c);
    CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 760, 520, 0, build_menu(), i, 0);
    title();
    ShowWindow(win, show);
    int n;
    WCHAR **v = CommandLineToArgvW(GetCommandLineW(), &n);
    if (v && n > 1) {
        if (GetFileAttributesW(v[1]) != INVALID_FILE_ATTRIBUTES) load(v[1]);
        else lstrcpynW(path, v[1], MAX_PATH), title();
    }
    ACCEL k[] = {
        { FCONTROL | FVIRTKEY, 'N', M_NEW }, { FCONTROL | FVIRTKEY, 'O', M_OPEN }, { FCONTROL | FVIRTKEY, 'S', M_SAVE }, { FCONTROL | FSHIFT | FVIRTKEY, 'S', M_SAVEAS },
        { FCONTROL | FVIRTKEY, 'F', M_FIND }, { FCONTROL | FVIRTKEY, 'H', M_REPL }, { FVIRTKEY, VK_F3, M_NEXT }, { FCONTROL | FVIRTKEY, 'A', M_ALL }, { FVIRTKEY, VK_F5, M_DATE },
    };
    HACCEL acc = CreateAcceleratorTableW(k, sizeof k / sizeof *k);
    MSG m;
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        if ((find_box && IsDialogMessageW(find_box, &m)) || TranslateAcceleratorW(win, acc, &m)) continue;
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    return (int)m.wParam;
}
