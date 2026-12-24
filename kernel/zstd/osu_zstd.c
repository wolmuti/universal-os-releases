/* Decompressione zstd dentro il kernel: tutto in un file, senza libreria C e senza registri SSE.
   I sorgenti nelle sottocartelle sono quelli ufficiali di zstd, non modificati. */
#define ZSTD_STATIC_LINKING_ONLY
#define ZSTD_DISABLE_ASM 1
#define DYNAMIC_BMI2 0
#define ZSTD_LEGACY_SUPPORT 0
#define ZSTD_TRACE 0
#define XXH_NO_XXH3 1
#define XXH_NAMESPACE ZSTD_
#define XXH_STATIC_LINKING_ONLY
#define XXH_IMPLEMENTATION
#define XXH_NO_STDLIB 1
#define ZSTD_DEPS_MALLOC
#include <stddef.h>
/* La memoria di lavoro e' fissa: queste non vengono mai chiamate. */
#define ZSTD_malloc(s) ((void)(s), (void *)0)
#define ZSTD_calloc(n, s) ((void)(n), (void)(s), (void *)0)
#define ZSTD_free(p) ((void)(p))
#include "common/zstd_deps.h"
#include "common/entropy_common.c"
#include "common/error_private.c"
#include "common/fse_decompress.c"
#include "common/zstd_common.c"
#include "common/xxhash.h"
#include "decompress/huf_decompress.c"
#include "decompress/zstd_ddict.c"
#include "decompress/zstd_decompress.c"
#include "decompress/zstd_decompress_block.c"

size_t osu_zstd_misura(void) { return ZSTD_estimateDCtxSize(); }

/* Decomprime un blocco usando `area` come memoria di lavoro. Restituisce la lunghezza o (size_t)-1. */
size_t osu_zstd(void *area, size_t area_len, void *dst, size_t cap, const void *src, size_t len) {
    ZSTD_DCtx *d = ZSTD_initStaticDCtx(area, area_len);
    if (!d) return (size_t)-1;
    size_t n = ZSTD_decompressDCtx(d, dst, cap, src, len);
    return ZSTD_isError(n) ? (size_t)-1 : n;
}
