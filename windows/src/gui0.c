#include "osu.h"
void queue_gone(void) {} void gui_flush(void) {}
int WINAPI MessageBoxW(HWND w, LPCWSTR t, LPCWSTR c, UINT f) { LOG("[%S] %S", c, t); return 1; }
int WINAPI MessageBoxA(HWND w, LPCSTR t, LPCSTR c, UINT f) { LOG("[%s] %s", c, t); return 1; }
