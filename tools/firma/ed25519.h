#pragma once
#include <stddef.h>
typedef struct { unsigned long long h[8], n; unsigned char buf[128]; } Sha512;
void sha512_init(Sha512 *s);
void sha512_add(Sha512 *s, const void *p, size_t n);
void sha512_end(Sha512 *s, unsigned char out[64]);
void ed25519_pubblica(unsigned char pub[32], const unsigned char seme[32]);
void ed25519_firma(unsigned char firma[64], const unsigned char *m, size_t n, const unsigned char seme[32]);
