// Programmi Mac su Universal OS: dichiarazioni comuni.
#pragma once
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;

struct nome { const char *n; void *p; };
extern const struct nome funzioni[];      // sys.c: cio' che su macOS e' diverso
extern const struct nome funzioni_rete[]; // rete.c

// sys.c
int l2m(int e);                    // numero d'errore di Linux -> di macOS
int m2l(int e);
void prepara_sistema(int argc, char **argv, char **envp, const char *exe);
void prepara_thread(void);         // registro GS del thread, dove macOS tiene i dati del thread
int e_mac(const char *path);       // un programma Mac da passare a osu-mac?
extern char eseguibile[4096];

// carica.c
void *trova(const char *nome);     // senza il trattino basso iniziale
int immagini(void);
const char *immagine_nome(unsigned i);
void *immagine_testa(unsigned i);
long immagine_scarto(unsigned i);
void *apri_libreria(const char *path);
void *simbolo_di(void *lib, const char *nome);
int inglese(void);
