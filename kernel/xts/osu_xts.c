/* AES-256 XTS con le istruzioni del processore, a settori da 512 byte.
   Usa i registri SSE: chi chiama (src/xts.rs) li salva prima e li rimette dopo. */
#include <wmmintrin.h>
#include <emmintrin.h>

typedef unsigned long long u64;

static __m128i mix(__m128i k, __m128i g) {
    k = _mm_xor_si128(k, _mm_slli_si128(k, 4));
    k = _mm_xor_si128(k, _mm_slli_si128(k, 4));
    k = _mm_xor_si128(k, _mm_slli_si128(k, 4));
    return _mm_xor_si128(k, g);
}

/* Le 15 chiavi di giro per cifrare e, se serve, le 15 per decifrare. */
void osu_aes_keys(const unsigned char *key, unsigned char *enc, unsigned char *dec) {
    __m128i r[15], a = _mm_loadu_si128((const void *)key), b = _mm_loadu_si128((const void *)(key + 16));
    r[0] = a;
    r[1] = b;
#define EVEN(i, c) a = r[i] = mix(a, _mm_shuffle_epi32(_mm_aeskeygenassist_si128(b, c), 0xff))
#define ODD(i) b = r[i] = mix(b, _mm_shuffle_epi32(_mm_aeskeygenassist_si128(a, 0), 0xaa))
    EVEN(2, 1); ODD(3); EVEN(4, 2); ODD(5); EVEN(6, 4); ODD(7); EVEN(8, 8); ODD(9);
    EVEN(10, 16); ODD(11); EVEN(12, 32); ODD(13); EVEN(14, 64);
    for (int i = 0; i < 15; i++) {
        _mm_storeu_si128((void *)(enc + i * 16), r[i]);
        if (dec)
            _mm_storeu_si128((void *)(dec + i * 16), i == 0 || i == 14 ? r[14 - i] : _mm_aesimc_si128(r[14 - i]));
    }
}

static inline __m128i twice(__m128i t) {
    __m128i c = _mm_and_si128(_mm_shuffle_epi32(_mm_srai_epi32(t, 31), 0x13), _mm_set_epi32(0, 1, 0, 0x87));
    return _mm_xor_si128(_mm_add_epi64(t, t), c);
}

/* `n` settori a partire dal numero `lba`. */
void osu_xts(const unsigned char *keys, const unsigned char *tweak, u64 lba, unsigned char *p, u64 n, int dec) {
    __m128i k[15], w[15];
    for (int i = 0; i < 15; i++) {
        k[i] = _mm_loadu_si128((const void *)(keys + i * 16));
        w[i] = _mm_loadu_si128((const void *)(tweak + i * 16));
    }
    for (; n; n--, lba++, p += 512) {
        __m128i t = _mm_xor_si128(_mm_set_epi64x(0, lba), w[0]);
        for (int i = 1; i < 14; i++)
            t = _mm_aesenc_si128(t, w[i]);
        t = _mm_aesenclast_si128(t, w[14]);
        for (int b = 0; b < 32; b += 4) {
            __m128i *q = (__m128i *)(p + b * 16), T[4], x[4];
            for (int j = 0; j < 4; j++) {
                T[j] = t;
                t = twice(t);
                x[j] = _mm_xor_si128(_mm_xor_si128(_mm_loadu_si128(q + j), T[j]), k[0]);
            }
            for (int i = 1; i < 14; i++)
                for (int j = 0; j < 4; j++)
                    x[j] = dec ? _mm_aesdec_si128(x[j], k[i]) : _mm_aesenc_si128(x[j], k[i]);
            for (int j = 0; j < 4; j++) {
                x[j] = dec ? _mm_aesdeclast_si128(x[j], k[14]) : _mm_aesenclast_si128(x[j], k[14]);
                _mm_storeu_si128(q + j, _mm_xor_si128(x[j], T[j]));
            }
        }
    }
}
