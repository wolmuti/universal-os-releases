// Funzioni chieste dai programmi grandi (la prima e' stata Acrobat) che non hanno un posto migliore.
#include "gui.h"
#include <shlwapi.h>
#include <wincred.h>
// L'area disegnata non si misura: a chi la chiede si risponde con tutto il contesto, che la contiene sempre.
UINT WINAPI SetBoundsRect(HDC h, const RECT *r, UINT f) { DC_ *d = dcget(h); if (!d) return 0; UINT o = d->bounds ? DCB_ENABLE | DCB_SET : DCB_DISABLE | DCB_RESET; if (f & DCB_ENABLE) d->bounds = 1; if (f & DCB_DISABLE) d->bounds = 0; return o; }
UINT WINAPI GetBoundsRect(HDC h, LPRECT r, UINT f) { DC_ *d = dcget(h); if (!d || !r) return 0; if (!d->bounds) { SetRectEmpty(r); return DCB_RESET; } GetClipBox(h, r); return IsRectEmpty(r) ? DCB_RESET : DCB_SET; }
BOOL WINAPI GetICMProfileW(HDC h, LPDWORD n, LPWSTR o) { SetLastError(ERROR_FILE_NOT_FOUND); return FALSE; }
BOOL WINAPI GetICMProfileA(HDC h, LPDWORD n, LPSTR o) { SetLastError(ERROR_FILE_NOT_FOUND); return FALSE; }
BOOL WINAPI IsGUIThread(BOOL c) { return TRUE; }
int WINAPI GetSystemDefaultLocaleName(LPWSTR o, int n) { return GetUserDefaultLocaleName(o, n); }
BOOL WINAPI PathIsFileSpecW(LPCWSTR p) { return p && !wcspbrk(p, L":\\"); }
BOOL WINAPI PathIsFileSpecA(LPCSTR p) { return p && !strpbrk(p, ":\\"); }
BOOL WINAPI CredReadW(LPCWSTR n, DWORD t, DWORD f, PCREDENTIALW *c) { if (c) *c = 0; SetLastError(ERROR_NOT_FOUND); return FALSE; }
BOOL WINAPI CredEnumerateW(LPCWSTR n, DWORD f, DWORD *k, PCREDENTIALW **c) { if (k) *k = 0; if (c) *c = 0; SetLastError(ERROR_NOT_FOUND); return FALSE; }
BOOL WINAPI CredDeleteW(LPCWSTR n, DWORD t, DWORD f) { SetLastError(ERROR_NOT_FOUND); return FALSE; }
void WINAPI CredFree(PVOID p) {}
