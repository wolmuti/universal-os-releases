// Suono: waveOut e PlaySound su /dev/audio-osu (48 kHz, 2 canali, 16 bit). Microfono, MIDI, mixer e lettori MCI
// non ci sono: le funzioni rispondono come su un computer Windows senza quelle periferiche.
#include "gui.h"
#include <mmsystem.h>
#include <mmreg.h>
typedef struct { CRITICAL_SECTION cs; HANDLE ev, th; WAVEFORMATEX f; DWORD_PTR cb, inst; DWORD fl; LPWAVEHDR first, last, loop; int loops; volatile int pause, stop, reset, busy; int isf; u64 done; int fd; u64 frac; int pl, pr; DWORD vol; } Wo;
static short campione(const u8 *p, int bits, int isf) {
    if (isf) { float v = *(const float *)p; v = v < -1 ? -1 : v > 1 ? 1 : v; return (short)(v * 32767); }
    return bits == 8 ? (short)((p[0] - 128) << 8) : bits == 16 ? *(const short *)p : bits == 24 ? (short)(p[1] | p[2] << 8) : *(const short *)(p + 2);
}
// Da qualsiasi frequenza a 48 kHz, unendo i punti con una retta. Restituisce i campioni doppi scritti.
static int converti(Wo *w, const u8 *s, int n, short *o) {
    int ch = w->f.nChannels, b = w->f.wBitsPerSample / 8, k = 0; u64 st = ((u64)w->f.nSamplesPerSec << 32) / 48000;
    for (int i = 0; i < n; i++, s += w->f.nBlockAlign) {
        int l = campione(s, b * 8, w->isf), r = ch > 1 ? campione(s + b, b * 8, w->isf) : l; u32 vl = w->vol & 0xFFFF, vr = w->vol >> 16; l = l * (int)(vl >> 1) >> 15; r = r * (int)(vr >> 1) >> 15;
        while (w->frac < 1ull << 32) { int t = (int)(w->frac >> 17); o[k * 2] = (short)(w->pl + ((l - w->pl) * t >> 15)); o[k * 2 + 1] = (short)(w->pr + ((r - w->pr) * t >> 15)); k++; w->frac += st; }
        w->frac -= 1ull << 32; w->pl = l; w->pr = r;
    }
    return k;
}
static void avvisa(Wo *w, UINT m, LPWAVEHDR h) {
    UINT k = w->fl & CALLBACK_TYPEMASK;
    if (k == CALLBACK_FUNCTION) ((void (CALLBACK *)(HWAVEOUT, UINT, DWORD_PTR, DWORD_PTR, DWORD_PTR))w->cb)((HWAVEOUT)w, m, w->inst, (DWORD_PTR)h, 0);
    else if (k == CALLBACK_WINDOW) PostMessageW((HWND)w->cb, m == WOM_DONE ? MM_WOM_DONE : m == WOM_OPEN ? MM_WOM_OPEN : MM_WOM_CLOSE, (WPARAM)w, (LPARAM)h);
    else if (k == CALLBACK_THREAD) PostThreadMessageW((DWORD)w->cb, m == WOM_DONE ? MM_WOM_DONE : m == WOM_OPEN ? MM_WOM_OPEN : MM_WOM_CLOSE, (WPARAM)w, (LPARAM)h);
    else if (k == CALLBACK_EVENT) SetEvent((HANDLE)w->cb);
}
static void finito(Wo *w, LPWAVEHDR h) { h->dwFlags = (h->dwFlags & ~WHDR_INQUEUE) | WHDR_DONE; avvisa(w, WOM_DONE, h); }
static DWORD WINAPI suona(void *a) {
    Wo *w = a; int pz = MAXI((int)w->f.nSamplesPerSec / 100, 1); short *o = xmalloc((SIZE_T)(48000 / 50 + 48000 * (u64)pz / w->f.nSamplesPerSec + 8) * 4);
    while (!w->stop) {
        EnterCriticalSection(&w->cs); LPWAVEHDR h = w->first; LeaveCriticalSection(&w->cs);
        if (!h || w->pause) { WaitForSingleObject(w->ev, 50); continue; }
        if (h->dwFlags & WHDR_BEGINLOOP && w->loop != h) { w->loop = h; w->loops = (int)h->dwLoops; }
        u32 at = 0, len = h->dwBufferLength / w->f.nBlockAlign; w->reset = 0; w->busy = 1;
        while (at < len && !w->stop && !w->reset) {
            if (w->pause) { WaitForSingleObject(w->ev, 50); continue; }
            int n = MINI(pz, (int)(len - at)), k = converti(w, (u8 *)h->lpData + (SIZE_T)at * w->f.nBlockAlign, n, o); u8 *p = (u8 *)o; k *= 4;
            while (k > 0) { i64 r = w->fd >= 0 ? sys3(S_WRITE, w->fd, P(p), k) : -5; if (r <= 0) { if (r == -4 || r == -11) continue; Sleep(n * 1000 / w->f.nSamplesPerSec); break; } p += r; k -= (int)r; }
            at += n; w->done += n;
        }
        w->busy = 0;
        if (w->stop || w->reset) continue; // waveOutReset restituisce lui i blocchi
        EnterCriticalSection(&w->cs); if (w->first != h) { LeaveCriticalSection(&w->cs); continue; }
        if (h->dwFlags & WHDR_ENDLOOP && w->loop && w->loops > 1) { w->loops--; w->first = w->loop; LeaveCriticalSection(&w->cs); continue; }
        LPWAVEHDR q = w->loop && h->dwFlags & WHDR_ENDLOOP ? w->loop : h; w->first = h->lpNext; if (!w->first) w->last = 0; if (h->dwFlags & WHDR_ENDLOOP) w->loop = 0; LeaveCriticalSection(&w->cs);
        for (LPWAVEHDR e = h->lpNext; q != e;) { LPWAVEHDR x = q->lpNext; finito(w, q); q = x; }
    }
    xfree(o); return 0;
}
static int formato(const WAVEFORMATEX *f, int *isf) { int t = f->wFormatTag; *isf = 0; if (t == WAVE_FORMAT_EXTENSIBLE) t = (int)((const WAVEFORMATEXTENSIBLE *)f)->SubFormat.Data1; if (t == 3 && f->wBitsPerSample == 32) *isf = 1; else if (t != 1) return 0; int b = f->wBitsPerSample; return f->nChannels >= 1 && f->nChannels <= 8 && f->nSamplesPerSec >= 1000 && f->nSamplesPerSec <= 384000 && (b == 8 || b == 16 || b == 24 || b == 32) && f->nBlockAlign == f->nChannels * b / 8; }
UINT WINAPI waveOutGetNumDevs(void) { return 1; }
MMRESULT WINAPI waveOutOpen(LPHWAVEOUT h, UINT d, LPCWAVEFORMATEX f, DWORD_PTR c, DWORD_PTR u, DWORD x) {
    int isf; if (d != WAVE_MAPPER && d) return MMSYSERR_BADDEVICEID; if (!f || !formato(f, &isf)) return WAVERR_BADFORMAT; if (x & WAVE_FORMAT_QUERY) return 0; if (!h) return MMSYSERR_INVALPARAM;
    Wo *w = xalloc(sizeof *w); w->f = *f; w->isf = isf; w->cb = c; w->inst = u; w->fl = x; w->vol = 0xFFFFFFFF; w->fd = (int)sys3(S_OPEN, P("/dev/audio-osu"), 1 | 02000000, 0);
    InitializeCriticalSection(&w->cs); w->ev = CreateEventW(0, FALSE, FALSE, 0); *h = (HWAVEOUT)w; avvisa(w, WOM_OPEN, 0); w->th = CreateThread(0, 65536, suona, w, 0, 0); return 0;
}
#define WO Wo *w = (Wo *)h; if (!w) return MMSYSERR_INVALHANDLE
MMRESULT WINAPI waveOutPrepareHeader(HWAVEOUT h, LPWAVEHDR p, UINT n) { WO; p->dwFlags = (p->dwFlags & (WHDR_BEGINLOOP | WHDR_ENDLOOP)) | WHDR_PREPARED; return 0; } MMRESULT WINAPI waveOutUnprepareHeader(HWAVEOUT h, LPWAVEHDR p, UINT n) { WO; if (p->dwFlags & WHDR_INQUEUE) return WAVERR_STILLPLAYING; p->dwFlags &= ~WHDR_PREPARED; return 0; }
MMRESULT WINAPI waveOutWrite(HWAVEOUT h, LPWAVEHDR p, UINT n) { WO; if (!(p->dwFlags & WHDR_PREPARED)) return WAVERR_UNPREPARED; if (p->dwFlags & WHDR_INQUEUE) return WAVERR_STILLPLAYING; EnterCriticalSection(&w->cs); p->dwFlags = (p->dwFlags & ~WHDR_DONE) | WHDR_INQUEUE; p->lpNext = 0; if (w->last) w->last->lpNext = p; else w->first = p; w->last = p; LeaveCriticalSection(&w->cs); SetEvent(w->ev); return 0; }
MMRESULT WINAPI waveOutReset(HWAVEOUT h) { WO; EnterCriticalSection(&w->cs); LPWAVEHDR p = w->first; w->first = w->last = w->loop = 0; w->reset = 1; w->pause = 0; w->done = 0; LeaveCriticalSection(&w->cs); if (GetCurrentThreadId() != GetThreadId(w->th)) while (w->busy) Sleep(1); while (p) { LPWAVEHDR x = p->lpNext; finito(w, p); p = x; } return 0; }
MMRESULT WINAPI waveOutPause(HWAVEOUT h) { WO; w->pause = 1; return 0; } MMRESULT WINAPI waveOutRestart(HWAVEOUT h) { WO; w->pause = 0; SetEvent(w->ev); return 0; } MMRESULT WINAPI waveOutBreakLoop(HWAVEOUT h) { WO; w->loops = 0; return 0; }
MMRESULT WINAPI waveOutClose(HWAVEOUT h) { WO; if (w->first) return WAVERR_STILLPLAYING; w->stop = 1; SetEvent(w->ev); if (GetCurrentThreadId() != GetThreadId(w->th)) WaitForSingleObject(w->th, 2000); if (w->fd >= 0) sys1(S_CLOSE, w->fd); avvisa(w, WOM_CLOSE, 0); CloseHandle(w->th); CloseHandle(w->ev); DeleteCriticalSection(&w->cs); xfree(w); return 0; }
MMRESULT WINAPI waveOutGetPosition(HWAVEOUT h, LPMMTIME t, UINT n) { WO; u64 d = w->done; switch (t->wType) { case TIME_BYTES: t->u.cb = (DWORD)(d * w->f.nBlockAlign); break; case TIME_MS: t->u.ms = (DWORD)(d * 1000 / w->f.nSamplesPerSec); break; default: t->wType = TIME_SAMPLES; t->u.sample = (DWORD)d; } return 0; }
MMRESULT WINAPI waveOutGetVolume(HWAVEOUT h, LPDWORD v) { *v = (ULONG_PTR)h > 65535 ? ((Wo *)h)->vol : 0xFFFFFFFF; return 0; } MMRESULT WINAPI waveOutSetVolume(HWAVEOUT h, DWORD v) { if ((ULONG_PTR)h > 65535) ((Wo *)h)->vol = v; return 0; } MMRESULT WINAPI waveOutGetID(HWAVEOUT h, LPUINT d) { *d = 0; return 0; } MMRESULT WINAPI waveOutGetPitch(HWAVEOUT h, LPDWORD d) { return MMSYSERR_NOTSUPPORTED; } MMRESULT WINAPI waveOutGetPlaybackRate(HWAVEOUT h, LPDWORD d) { return MMSYSERR_NOTSUPPORTED; } MMRESULT WINAPI waveOutSetPlaybackRate(HWAVEOUT h, DWORD d) { return MMSYSERR_NOTSUPPORTED; } MMRESULT WINAPI waveOutMessage(HWAVEOUT h, UINT m, DWORD_PTR a, DWORD_PTR b) { return MMSYSERR_NOTSUPPORTED; }
MMRESULT WINAPI waveOutGetDevCapsW(UINT_PTR d, LPWAVEOUTCAPSW c, UINT n) { WAVEOUTCAPSW k = { 1, 1, 0x100, L"Universal OS", 0xFFFFF, 2, 0, WAVECAPS_VOLUME | WAVECAPS_LRVOLUME | WAVECAPS_SAMPLEACCURATE }; if (d != WAVE_MAPPER && d != (UINT_PTR)-1 && d) return MMSYSERR_BADDEVICEID; memcpy(c, &k, MINI(n, sizeof k)); return 0; }
MMRESULT WINAPI waveOutGetDevCapsA(UINT_PTR d, LPWAVEOUTCAPSA c, UINT n) { WAVEOUTCAPSA k = { 1, 1, 0x100, "Universal OS", 0xFFFFF, 2, 0, WAVECAPS_VOLUME | WAVECAPS_LRVOLUME | WAVECAPS_SAMPLEACCURATE }; if (d != WAVE_MAPPER && d != (UINT_PTR)-1 && d) return MMSYSERR_BADDEVICEID; memcpy(c, &k, MINI(n, sizeof k)); return 0; }
MMRESULT WINAPI waveOutGetErrorTextA(MMRESULT e, LPSTR s, UINT n) { sfA(s, n, "Errore audio %u", e); return 0; } MMRESULT WINAPI waveOutGetErrorTextW(MMRESULT e, LPWSTR s, UINT n) { sfW(s, n, L"Errore audio %u", e); return 0; } MMRESULT WINAPI waveInGetErrorTextA(MMRESULT e, LPSTR s, UINT n) { return waveOutGetErrorTextA(e, s, n); }

// ---------------- PlaySound: file .wav, risorse e memoria ----------------
typedef struct { u8 *p; int own; u32 n; DWORD f; } Ps; static volatile LONG g_giro; static HANDLE g_ps;
static int wav(const u8 *p, u32 n, WAVEFORMATEXTENSIBLE *f, const u8 **d, u32 *dn) { if (n < 12 || memcmp(p, "RIFF", 4) || memcmp(p + 8, "WAVE", 4)) return 0; u32 at = 12; int ok = 0; *d = 0; while (at + 8 <= n) { u32 z = *(u32 *)(p + at + 4); if (z > n - at - 8) z = n - at - 8; if (!memcmp(p + at, "fmt ", 4) && z >= 16) { memset(f, 0, sizeof *f); memcpy(f, p + at + 8, MINI(z, sizeof *f)); ok = 1; } else if (!memcmp(p + at, "data", 4)) { *d = p + at + 8; *dn = z; } at += 8 + z + (z & 1); } return ok && *d; }
static DWORD WINAPI pst(void *a) {
    Ps *s = a; LONG g = g_giro; WAVEFORMATEXTENSIBLE f; const u8 *d; u32 n; HWAVEOUT h; HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    if (wav(s->p, s->n, &f, &d, &n) && !waveOutOpen(&h, WAVE_MAPPER, &f.Format, (DWORD_PTR)ev, 0, CALLBACK_EVENT)) {
        do { WAVEHDR w = { (LPSTR)d, n }; waveOutPrepareHeader(h, &w, sizeof w); waveOutWrite(h, &w, sizeof w); while (!(w.dwFlags & WHDR_DONE) && g == g_giro) WaitForSingleObject(ev, 30); if (g != g_giro) waveOutReset(h); } while (s->f & SND_LOOP && g == g_giro);
        waveOutClose(h);
    }
    CloseHandle(ev); if (s->own) xfree(s->p); xfree(s); return 0;
}
BOOL WINAPI PlaySoundW(LPCWSTR s, HMODULE m, DWORD f) {
    if (f & SND_NOSTOP && g_ps && WaitForSingleObject(g_ps, 0) == WAIT_TIMEOUT) return FALSE; InterlockedIncrement(&g_giro); if (g_ps) { WaitForSingleObject(g_ps, 1000); CloseHandle(g_ps); g_ps = 0; } if (!s || f & SND_PURGE) return TRUE;
    Ps *q = xalloc(sizeof *q); q->f = f; if ((f & SND_RESOURCE) == SND_RESOURCE) { HRSRC r = FindResourceW(m, s, L"WAVE"); if (r) { q->p = LockResource(LoadResource(m, r)); q->n = SizeofResource(m, r); } } else if (f & SND_MEMORY) { q->p = (u8 *)s; q->n = *(u32 *)(q->p + 4) + 8; }
    else if (!(f & SND_ALIAS)) { HANDLE h = CreateFileW(s, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0); if (h != INVALID_HANDLE_VALUE) { DWORD k; q->n = GetFileSize(h, 0); q->p = xmalloc(q->n + 1); q->own = 1; ReadFile(h, q->p, q->n, &k, 0); q->n = k; CloseHandle(h); } }
    if (!q->p) { xfree(q); return !!(f & SND_ALIAS); } if (f & SND_ASYNC) { g_ps = CreateThread(0, 65536, pst, q, 0, 0); return TRUE; } pst(q); return TRUE;
}
BOOL WINAPI PlaySoundA(LPCSTR s, HMODULE m, DWORD f) { if (!s || f & SND_MEMORY || ISRES(s)) return PlaySoundW((LPCWSTR)s, m, f); WCHAR *w = A2W(s); BOOL r = PlaySoundW(w, m, f); xfree(w); return r; } BOOL WINAPI sndPlaySoundW(LPCWSTR s, UINT f) { return PlaySoundW(s, 0, f & ~SND_ALIAS); } BOOL WINAPI sndPlaySoundA(LPCSTR s, UINT f) { return PlaySoundA(s, 0, f & ~SND_ALIAS); }
BOOL WINAPI MessageBeep(UINT t) { static short b[2400]; static WAVEFORMATEX f = { 1, 1, 24000, 48000, 2, 16 }; static u8 *w; if (!w) { for (int i = 0; i < 2400; i++) { extern float sinf(float); float e = i < 100 ? i / 100.f : (2400 - i) / 2300.f; b[i] = (short)(sinf(i * .18f) * 7000 * e * e); } u8 *p = xalloc(44 + sizeof b); memcpy(p, "RIFF", 4); *(u32 *)(p + 4) = 36 + sizeof b; memcpy(p + 8, "WAVEfmt ", 8); *(u32 *)(p + 16) = 16; memcpy(p + 20, &f, 16); memcpy(p + 36, "data", 4); *(u32 *)(p + 40) = sizeof b; memcpy(p + 44, b, sizeof b); w = p; } return PlaySoundW((LPCWSTR)w, 0, SND_MEMORY | SND_ASYNC | SND_NOSTOP); }

// ---------------- periferiche che non ci sono ----------------
#define NODEV { return MMSYSERR_BADDEVICEID; }
#define NOHND { return MMSYSERR_INVALHANDLE; }
UINT WINAPI waveInGetNumDevs(void) { return 0; } MMRESULT WINAPI waveInOpen(LPHWAVEIN h, UINT d, LPCWAVEFORMATEX f, DWORD_PTR c, DWORD_PTR u, DWORD x) NODEV MMRESULT WINAPI waveInGetDevCapsA(UINT_PTR d, LPWAVEINCAPSA c, UINT n) NODEV MMRESULT WINAPI waveInGetDevCapsW(UINT_PTR d, LPWAVEINCAPSW c, UINT n) NODEV MMRESULT WINAPI waveInClose(HWAVEIN h) NOHND MMRESULT WINAPI waveInStart(HWAVEIN h) NOHND MMRESULT WINAPI waveInStop(HWAVEIN h) NOHND MMRESULT WINAPI waveInReset(HWAVEIN h) NOHND MMRESULT WINAPI waveInAddBuffer(HWAVEIN h, LPWAVEHDR p, UINT n) NOHND MMRESULT WINAPI waveInPrepareHeader(HWAVEIN h, LPWAVEHDR p, UINT n) NOHND MMRESULT WINAPI waveInUnprepareHeader(HWAVEIN h, LPWAVEHDR p, UINT n) NOHND
UINT WINAPI midiOutGetNumDevs(void) { return 0; } UINT WINAPI midiInGetNumDevs(void) { return 0; } MMRESULT WINAPI midiOutOpen(LPHMIDIOUT h, UINT d, DWORD_PTR c, DWORD_PTR u, DWORD x) NODEV MMRESULT WINAPI midiOutGetDevCapsA(UINT_PTR d, LPMIDIOUTCAPSA c, UINT n) NODEV MMRESULT WINAPI midiOutGetDevCapsW(UINT_PTR d, LPMIDIOUTCAPSW c, UINT n) NODEV MMRESULT WINAPI midiOutClose(HMIDIOUT h) NOHND MMRESULT WINAPI midiOutReset(HMIDIOUT h) NOHND MMRESULT WINAPI midiOutShortMsg(HMIDIOUT h, DWORD m) NOHND MMRESULT WINAPI midiOutLongMsg(HMIDIOUT h, LPMIDIHDR p, UINT n) NOHND MMRESULT WINAPI midiOutPrepareHeader(HMIDIOUT h, LPMIDIHDR p, UINT n) NOHND MMRESULT WINAPI midiOutUnprepareHeader(HMIDIOUT h, LPMIDIHDR p, UINT n) NOHND MMRESULT WINAPI midiOutGetVolume(HMIDIOUT h, LPDWORD v) NOHND MMRESULT WINAPI midiOutSetVolume(HMIDIOUT h, DWORD v) NOHND
UINT WINAPI mixerGetNumDevs(void) { return 0; } MMRESULT WINAPI mixerOpen(LPHMIXER h, UINT d, DWORD_PTR c, DWORD_PTR u, DWORD x) NODEV MMRESULT WINAPI mixerClose(HMIXER h) NOHND MMRESULT WINAPI mixerGetLineInfoA(HMIXEROBJ h, LPMIXERLINEA l, DWORD x) NOHND MMRESULT WINAPI mixerGetLineInfoW(HMIXEROBJ h, LPMIXERLINEW l, DWORD x) NOHND MMRESULT WINAPI mixerGetLineControlsA(HMIXEROBJ h, LPMIXERLINECONTROLSA l, DWORD x) NOHND MMRESULT WINAPI mixerGetLineControlsW(HMIXEROBJ h, LPMIXERLINECONTROLSW l, DWORD x) NOHND MMRESULT WINAPI mixerGetControlDetailsA(HMIXEROBJ h, LPMIXERCONTROLDETAILS l, DWORD x) NOHND MMRESULT WINAPI mixerGetControlDetailsW(HMIXEROBJ h, LPMIXERCONTROLDETAILS l, DWORD x) NOHND MMRESULT WINAPI mixerSetControlDetails(HMIXEROBJ h, LPMIXERCONTROLDETAILS l, DWORD x) NOHND MMRESULT WINAPI mixerGetID(HMIXEROBJ h, UINT *d, DWORD x) NODEV
MMRESULT WINAPI joyGetDevCapsA(UINT_PTR i, LPJOYCAPSA c, UINT n) { return MMSYSERR_NODRIVER; } MMRESULT WINAPI joyGetDevCapsW(UINT_PTR i, LPJOYCAPSW c, UINT n) { return MMSYSERR_NODRIVER; } LRESULT WINAPI DefDriverProc(DWORD_PTR i, HDRVR h, UINT m, LPARAM a, LPARAM b) { return m == DRV_LOAD || m == DRV_ENABLE || m == DRV_FREE || m == DRV_DISABLE; }
MCIERROR WINAPI mciSendStringA(LPCSTR c, LPSTR r, UINT n, HWND w) { if (r && n) *r = 0; return MCIERR_INVALID_DEVICE_NAME; } MCIERROR WINAPI mciSendStringW(LPCWSTR c, LPWSTR r, UINT n, HWND w) { if (r && n) *r = 0; return MCIERR_INVALID_DEVICE_NAME; } MCIERROR WINAPI mciSendCommandA(MCIDEVICEID d, UINT m, DWORD_PTR a, DWORD_PTR b) { return MCIERR_INVALID_DEVICE_NAME; } MCIERROR WINAPI mciSendCommandW(MCIDEVICEID d, UINT m, DWORD_PTR a, DWORD_PTR b) { return MCIERR_INVALID_DEVICE_NAME; } BOOL WINAPI mciGetErrorStringA(MCIERROR e, LPSTR s, UINT n) { sfA(s, n, "Periferica non disponibile"); return TRUE; } BOOL WINAPI mciGetErrorStringW(MCIERROR e, LPWSTR s, UINT n) { sfW(s, n, L"Periferica non disponibile"); return TRUE; }

// ---------------- mmio: lettura a pezzi di file RIFF ----------------
typedef struct { HANDLE f; const u8 *p; LONG n, at; } Mm;
HMMIO WINAPI mmioOpenW(LPWSTR f, LPMMIOINFO i, DWORD x) { Mm *m = xalloc(sizeof *m); if (!f && i && i->fccIOProc == FOURCC_MEM) { m->p = (u8 *)i->pchBuffer; m->n = i->cchBuffer; return (HMMIO)m; } if (!f || x & (MMIO_WRITE | MMIO_READWRITE | MMIO_CREATE)) { xfree(m); return 0; } m->f = CreateFileW(f, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0); if (m->f == INVALID_HANDLE_VALUE) { xfree(m); if (i) i->wErrorRet = MMIOERR_FILENOTFOUND; return 0; } m->n = GetFileSize(m->f, 0); return (HMMIO)m; }
HMMIO WINAPI mmioOpenA(LPSTR f, LPMMIOINFO i, DWORD x) { WCHAR *w = f ? A2W(f) : 0; HMMIO h = mmioOpenW(w, i, x); xfree(w); return h; } MMRESULT WINAPI mmioClose(HMMIO h, UINT f) { Mm *m = (Mm *)h; if (m->f) CloseHandle(m->f); xfree(m); return 0; }
LONG WINAPI mmioSeek(HMMIO h, LONG o, int w) { Mm *m = (Mm *)h; LONG a = w == 0 ? o : w == 1 ? m->at + o : m->n + o; if (a < 0 || a > m->n) return -1; return m->at = a; } LONG WINAPI mmioRead(HMMIO h, HPSTR b, LONG n) { Mm *m = (Mm *)h; if (n > m->n - m->at) n = m->n - m->at; if (n <= 0) return 0; if (m->p) memcpy(b, m->p + m->at, n); else { DWORD k = 0; SetFilePointer(m->f, m->at, 0, FILE_BEGIN); ReadFile(m->f, b, n, &k, 0); n = (LONG)k; } m->at += n; return n; }
MMRESULT WINAPI mmioDescend(HMMIO h, LPMMCKINFO c, const MMCKINFO *p, UINT f) { FOURCC id = c->ckid, ty = c->fccType; for (;;) { u32 k[2]; Mm *m = (Mm *)h; if (p && m->at >= (LONG)(p->dwDataOffset + p->cksize)) return MMIOERR_CHUNKNOTFOUND; if (mmioRead(h, (HPSTR)k, 8) != 8) return MMIOERR_CHUNKNOTFOUND; c->ckid = k[0]; c->cksize = k[1]; c->dwDataOffset = m->at; c->dwFlags = 0; c->fccType = 0; if (k[0] == FOURCC_RIFF || k[0] == FOURCC_LIST) mmioRead(h, (HPSTR)&c->fccType, 4); if (!(f & (MMIO_FINDCHUNK | MMIO_FINDRIFF | MMIO_FINDLIST)) || (f & MMIO_FINDCHUNK && k[0] == id) || (f & MMIO_FINDRIFF && k[0] == FOURCC_RIFF && c->fccType == ty) || (f & MMIO_FINDLIST && k[0] == FOURCC_LIST && c->fccType == ty)) return 0; if (mmioSeek(h, c->dwDataOffset + c->cksize + (c->cksize & 1), 0) < 0) return MMIOERR_CHUNKNOTFOUND; } }
MMRESULT WINAPI mmioAscend(HMMIO h, LPMMCKINFO c, UINT f) { return mmioSeek(h, MINI((LONG)(c->dwDataOffset + c->cksize + (c->cksize & 1)), ((Mm *)h)->n), 0) < 0 ? MMIOERR_CANNOTSEEK : 0; }
