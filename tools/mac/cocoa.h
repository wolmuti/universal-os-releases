// Fra carica.c e cocoa.m (la libreria osu-cocoa.so, caricata solo per i programmi con finestre).
#pragma once
#include <stdint.h>
struct cocoa_img { int i; void *base; };
// carica.c
void *cocoa_sezione(int img, const char *segmento, const char *sezione, uint64_t *dimensione);
int cocoa_dentro(const void *indirizzo);   // appartiene a un programma Mac caricato?
// cocoa.m
int cocoa_avvia(int argc, char **argv, char **envp, const char *exe);
void *cocoa_trova(const char *nome);
void cocoa_registra(const struct cocoa_img *imgs, int n);
