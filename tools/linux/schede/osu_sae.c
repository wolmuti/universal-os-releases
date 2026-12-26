// SPDX-License-Identifier: GPL-2.0
/*
 * Universal OS by wolmuti: WPA3 (SAE, group 19 with the "hunting and pecking" loop), the part
 * that wpa_supplicant usually plays. IEEE 802.11-2020, 12.4.
 */
#include <linux/kernel.h>
#include <linux/math.h>
#include <linux/string.h>
#include <crypto/ecc_curve.h>
#include <crypto/ecdh.h>
#include <crypto/internal/ecc.h>
#include <crypto/sha2.h>
#include <crypto/utils.h>
#include <linux/random.h>
#include <linux/slab.h>
#include <linux/unaligned.h>
#include "osu_sae.h"

#define ND 4		/* P-256: four 64 bit digits */
#define ROUNDS 40	/* always all of them: the time must not tell where the point was found */

static void to_be(const u64 *v, u8 *out)
{
	int i;

	for (i = 0; i < ND; i++)
		put_unaligned_be64(v[ND - 1 - i], out + 8 * i);
}

static void hmac(const u8 *key, int kl, u8 *out, const u8 *a, int al, const u8 *b, int bl)
{
	struct hmac_sha256_ctx x;

	hmac_sha256_init_usingrawkey(&x, key, kl);
	hmac_sha256_update(&x, a, al);
	if (bl)
		hmac_sha256_update(&x, b, bl);
	hmac_sha256_final(&x, out);
}

/* KDF of 12.7.1.7.2 */
static void kdf(const u8 *key, const char *label, const u8 *ctx, int cl, u8 *out, int len)
{
	int i;

	for (i = 0; i < len / 32; i++) {
		struct hmac_sha256_ctx x;
		u8 n[2];

		hmac_sha256_init_usingrawkey(&x, key, 32);
		put_unaligned_le16(i + 1, n);
		hmac_sha256_update(&x, n, 2);
		hmac_sha256_update(&x, label, strlen(label));
		hmac_sha256_update(&x, ctx, cl);
		put_unaligned_le16(len * 8, n);
		hmac_sha256_update(&x, n, 2);
		hmac_sha256_final(&x, out + 32 * i);
	}
}

static void mod_add(u64 *r, const u64 *a, const u64 *b, const u64 *m)
{
	u64 c[ND];

	/* a - (m - b): no overflow to look after */
	vli_sub(c, m, b, ND);
	if (vli_cmp(a, c, ND) >= 0) {
		vli_sub(r, a, c, ND);
	} else {
		vli_sub(c, c, a, ND);
		vli_sub(r, m, c, ND);
	}
}

/* The square root of `v`; false if there is none. */
static bool root(u64 *y, const u64 *v, const struct ecc_curve *k)
{
	u64 e[ND], r[ND] = { 1 }, chk[ND];
	int i;

	/* p = 3 mod 4: v^((p+1)/4) */
	memcpy(e, k->p, sizeof(e));
	for (i = 0; i < ND && !++e[i]; i++)
		;
	for (i = 0; i < ND; i++)
		e[i] = e[i] >> 2 | (i + 1 < ND ? e[i + 1] << 62 : 0);
	for (i = 255; i >= 0; i--) {
		vli_mod_mult_slow(r, r, r, k->p, ND);
		if (e[i / 64] >> (i % 64) & 1)
			vli_mod_mult_slow(r, r, v, k->p, ND);
	}
	vli_mod_mult_slow(chk, r, r, k->p, ND);
	memcpy(y, r, sizeof(r));
	return !vli_cmp(chk, v, ND);
}

/* The point that password and addresses lead to. */
static int make_pwe(struct sae *s, const char *pass, const u8 *me, const u8 *ap)
{
	const struct ecc_curve *k = s->k;
	u8 key[12], seed[32], b[32], pb[32], n, odd = 0;
	u64 x[ND], y[ND], t[ND];
	bool found = false, big = memcmp(me, ap, 6) > 0;

	memcpy(key, big ? me : ap, 6);
	memcpy(key + 6, big ? ap : me, 6);
	to_be(k->p, pb);
	for (n = 1; n <= ROUNDS; n++) {
		bool ok;

		hmac(key, 12, seed, pass, strlen(pass), &n, 1);
		kdf(seed, "SAE Hunting and Pecking", pb, 32, b, 32);
		ecc_swap_digits((u64 *)b, t, ND);
		ok = vli_cmp(t, k->p, ND) < 0;
		if (!ok)
			memset(t, 0, sizeof(t));
		memcpy(x, t, sizeof(x));
		/* y^2 = x^3 + ax + b */
		vli_mod_mult_slow(y, x, x, k->p, ND);
		mod_add(y, y, k->a, k->p);
		vli_mod_mult_slow(y, y, x, k->p, ND);
		mod_add(y, y, k->b, k->p);
		ok &= root(t, y, k);
		if (ok && !found) {
			found = true;
			odd = seed[31] & 1;
			memcpy(s->px, x, sizeof(x));
			memcpy(s->py, t, sizeof(t));
		}
		cond_resched();
	}
	if (!found)
		return -ENOENT;
	if ((s->py[0] & 1) != odd)
		vli_sub(s->py, k->p, s->py, ND);
	memzero_explicit(seed, sizeof(seed));
	return 0;
}

/* r = a*P + b*Q */
static void combine(u64 *rx, u64 *ry, const u64 *a, u64 *px, u64 *py, const u64 *b, u64 *qx,
		    u64 *qy, const struct ecc_curve *k)
{
	u64 tx[ND], ty[ND];		/* the result is written while the points are still read */
	struct ecc_point r = ECC_POINT_INIT(tx, ty, ND);
	struct ecc_point p = ECC_POINT_INIT(px, py, ND), q = ECC_POINT_INIT(qx, qy, ND);

	ecc_point_mult_shamir(&r, a, &p, b, &q, k);
	memcpy(rx, tx, sizeof(tx));
	memcpy(ry, ty, sizeof(ty));
}

int osu_sae_start(struct sae *s, const char *pass, const u8 *me, const u8 *ap)
{
	static const u64 zero[ND];
	u64 mask[ND], ex[ND], ey[ND];
	int err;

	memset(s, 0, sizeof(*s));
	s->k = ecc_get_curve(ECC_CURVE_NIST_P256);
	if (!s->k)
		return -ENOENT;
	err = make_pwe(s, pass, me, ap);
	if (err)
		return err;
	do {
		err = ecc_gen_privkey(ECC_CURVE_NIST_P256, ND, s->rnd) ?:
		      ecc_gen_privkey(ECC_CURVE_NIST_P256, ND, mask);
		if (err)
			return err;
		mod_add(s->scalar, s->rnd, mask, s->k->n);
	} while (vli_num_bits(s->scalar, ND) < 2);
	/* the element is the opposite of mask * PWE */
	combine(ex, ey, mask, s->px, s->py, zero, (u64 *)s->k->g.x, (u64 *)s->k->g.y, s->k);
	vli_sub(ey, s->k->p, ey, ND);
	to_be(s->scalar, s->mine);
	to_be(ex, s->mine + 32);
	to_be(ey, s->mine + 64);
	memzero_explicit(mask, sizeof(mask));
	return 0;
}

/* The first message: transaction, status, group, token when the access point wants one. */
int osu_sae_commit(struct sae *s, u8 *out)
{
	put_unaligned_le16(1, out);
	put_unaligned_le16(0, out + 2);
	put_unaligned_le16(19, out + 4);
	memcpy(out + 6, s->token, s->token_len);
	memcpy(out + 6 + s->token_len, s->mine, 96);
	return 6 + s->token_len + 96;
}

static void confirm_code(struct sae *s, u16 n, const u8 *a, const u8 *b, u8 *out)
{
	struct hmac_sha256_ctx x;
	u8 c[2];

	put_unaligned_le16(n, c);
	hmac_sha256_init_usingrawkey(&x, s->kck, 32);
	hmac_sha256_update(&x, c, 2);
	hmac_sha256_update(&x, a, 96);
	hmac_sha256_update(&x, b, 96);
	hmac_sha256_final(&x, out);
}

int osu_sae_confirm(struct sae *s, u8 *out)
{
	put_unaligned_le16(2, out);
	put_unaligned_le16(0, out + 2);
	put_unaligned_le16(1, out + 4);
	confirm_code(s, 1, s->mine, s->theirs, out + 6);
	return 6 + 32;
}

/* The answer to the commit, from the group on. */
static int their_commit(struct sae *s, const u8 *d, int n)
{
	static const u64 one[ND] = { 1 };
	static const u8 zero[32];
	struct ecc_point e;
	u64 sc[ND], ex[ND], ey[ND], qx[ND], qy[ND], sum[ND];
	u8 kx[32], seed[32], ctx[32], out[64];

	if (n < 98 || get_unaligned_le16(d) != 19)
		return -EINVAL;
	memcpy(s->theirs, d + 2, 96);
	/* our own numbers sent back would prove nothing */
	if (!memcmp(s->theirs, s->mine, 96))
		return -EINVAL;
	vli_from_be64(sc, s->theirs, ND);
	vli_from_be64(ex, s->theirs + 32, ND);
	vli_from_be64(ey, s->theirs + 64, ND);
	e = ECC_POINT_INIT(ex, ey, ND);
	if (vli_num_bits(sc, ND) < 2 || vli_cmp(sc, s->k->n, ND) >= 0 ||
	    ecc_is_pubkey_valid_partial(s->k, &e))
		return -EINVAL;
	/* K = rnd * (their scalar * PWE + their element) */
	combine(qx, qy, sc, s->px, s->py, one, ex, ey, s->k);
	e = ECC_POINT_INIT(qx, qy, ND);
	if (ecc_point_is_zero(&e))
		return -EINVAL;
	memset(sum, 0, sizeof(sum));
	combine(qx, qy, s->rnd, qx, qy, sum, (u64 *)s->k->g.x, (u64 *)s->k->g.y, s->k);
	to_be(qx, kx);
	hmac(zero, 32, seed, kx, 32, NULL, 0);
	mod_add(sum, s->scalar, sc, s->k->n);
	to_be(sum, ctx);
	kdf(seed, "SAE KCK and PMK", ctx, 32, out, 64);
	memcpy(s->kck, out, 32);
	memcpy(s->pmk, out + 32, 32);
	memzero_explicit(out, sizeof(out));
	memzero_explicit(kx, sizeof(kx));
	return 0;
}

/*
 * What the access point says, from the transaction number on. SAE_* tells what comes next,
 * a negative number that it is over.
 */
int osu_sae_hear(struct sae *s, const u8 *d, int n)
{
	int seq, status;
	u8 want[32];

	if (n < 4)
		return SAE_WAIT;
	seq = get_unaligned_le16(d);
	status = get_unaligned_le16(d + 2);
	if (seq == 1 && !s->half) {
		if (status == 76 && !s->token_len && n > 6 && n - 6 <= sizeof(s->token)) {
			s->token_len = n - 6;		/* busy: it wants its ticket back */
			memcpy(s->token, d + 6, s->token_len);
			return SAE_AGAIN;
		}
		if (status)
			return -EPROTO;
		if (their_commit(s, d + 4, n - 4))
			return -EPROTO;
		s->half = true;
		return SAE_CONFIRM;
	}
	if (seq == 2 && s->half) {
		if (status)
			return -EACCES;
		if (n < 38)
			return -EPROTO;
		confirm_code(s, get_unaligned_le16(d + 4), s->theirs, s->mine, want);
		return crypto_memneq(want, d + 6, 32) ? -EACCES : SAE_DONE;
	}
	return SAE_WAIT;
}
