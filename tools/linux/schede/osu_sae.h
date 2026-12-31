/* SPDX-License-Identifier: GPL-2.0 */
#ifndef OSU_SAE_H
#define OSU_SAE_H
#include <linux/types.h>

struct ecc_curve;
struct sae {
	const struct ecc_curve *k;
	u64 px[4], py[4], rnd[4], scalar[4];
	u8 mine[96], theirs[96], token[256], kck[32], pmk[32];
	int token_len;
	bool half;
};
enum { SAE_WAIT, SAE_AGAIN, SAE_CONFIRM, SAE_DONE };
#define SAE_ROOM 400

int osu_sae_start(struct sae *s, const char *pass, const u8 *me, const u8 *ap);
int osu_sae_commit(struct sae *s, u8 *out);
int osu_sae_confirm(struct sae *s, u8 *out);
int osu_sae_hear(struct sae *s, const u8 *d, int n);
#endif
