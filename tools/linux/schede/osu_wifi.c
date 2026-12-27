// SPDX-License-Identifier: GPL-2.0
/*
 * Universal OS by wolmuti: bridge between the network cards driven by this kernel and the
 * network stack of Universal OS.
 *
 * One descriptor carries everything, one message per read or write:
 *   'F' card frame        an Ethernet frame
 *   'T' text              a command (to us) or a piece of news (from us), fields split by tabs
 *
 * There is no user space here, so the parts that wpa_supplicant usually plays (choosing the
 * access point, WPA2 and WPA3 handshakes, group keys) are done here and in osu_sae.c.
 */
#include <crypto/aes.h>
#include <crypto/hash.h>
#include <crypto/sha1.h>
#include <crypto/sha2.h>
#include <crypto/utils.h>
#include <linux/etherdevice.h>
#include <linux/fs_struct.h>
#include <linux/init_syscalls.h>
#include <linux/ctype.h>
#include <linux/hex.h>
#include <linux/if_arp.h>
#include <linux/interrupt.h>
#include <linux/kthread.h>
#include <linux/reboot.h>
#include <linux/rtnetlink.h>
#include <linux/unaligned.h>
#include <net/cfg80211.h>
#include <irq_kern.h>
#include <irq_user.h>
#include <kern_util.h>
#include <os.h>
#include <osu.h>
#include "core.h"
#include "rdev-ops.h"
#include "nl80211.h"
#include "osu_sae.h"

#define MAX_CARDS 8
#define MAX_KNOWN 32

#define RSN_MFPR	 BIT(6)
#define RSN_MFPC	 BIT(7)

#define K_PAIR	 0x0008
#define K_INST	 0x0040
#define K_ACK	 0x0080
#define K_MIC	 0x0100
#define K_SECURE 0x0200
#define K_ENC	 0x1000

struct eapol_key {
	u8 ver, type;
	__be16 len;
	u8 desc;
	__be16 info, key_len;
	u8 replay[8], nonce[32], iv[16], rsc[8], id[8], mic[16];
	__be16 data_len;
	u8 data[];
} __packed;

struct rsn {
	u32 group;
	bool ccmp, psk, psk256, sae, eap;
	u16 caps;
};

struct known {
	u8 ssid[32], len;
	char pass[65];			/* empty: open network */
	u8 pmk[32];
	bool ready;
};

enum { S_IDLE, S_SCAN, S_SAE, S_JOIN, S_KEYS, S_UP };

struct card {
	struct net_device *dev;
	int state;
	unsigned long since, next_scan, last_news;
	bool link, wants_list;
	/* the network we are joining */
	struct known net;
	u8 bssid[ETH_ALEN];
	int freq;
	struct rsn rsn;
	u8 ie[64], ie_len;
	u8 ap_ie[64], ap_ie_len;
	bool sha256, mfp, got1, got3, installed;
	u8 pmk[32], anonce[32], snonce[32], ptk[48], replay[8], tk[16];
	struct { u8 bssid[ETH_ALEN]; unsigned long until; } bad[8];
	struct sk_buff_head eapol, auth;
	struct sae *sae;		/* WPA3: only while joining */
	bool wpa3;
	struct ieee80211_channel *ch;
};

static struct card *cards[MAX_CARDS];
static struct known known[MAX_KNOWN];
static struct known only;		/* the network just picked by the user */
static bool only_set, off;
static int net_fd = -1;
static char *solo_p;		/* tests: leave the other cards alone */
core_param(osu_solo, solo_p, charp, 0);
static DECLARE_WAIT_QUEUE_HEAD(wq);
static struct sk_buff_head commands;
static atomic_t kick;

static void wake(void)
{
	atomic_set(&kick, 1);
	wake_up(&wq);
}

static __printf(1, 2) void tell(const char *fmt, ...)
{
	char b[512];
	va_list a;
	int n;

	b[0] = 'T';
	va_start(a, fmt);
	n = vscnprintf(b + 1, sizeof(b) - 1, fmt, a);
	va_end(a);
	os_write_file(net_fd, b, n + 1);
}

static bool is_wifi(struct net_device *d)
{
	return d->ieee80211_ptr && d->ieee80211_ptr->iftype == NL80211_IFTYPE_STATION;
}

static void remember(const struct known *k)
{
	int i;

	for (i = 0; i < MAX_KNOWN; i++)
		if (known[i].len == k->len && !memcmp(known[i].ssid, k->ssid, k->len))
			break;
	if (i == MAX_KNOWN)
		for (i = 0; i < MAX_KNOWN - 1 && known[i].len; i++)
			;
	known[i] = *k;
}

/* ---- packets ---- */

static rx_handler_result_t from_card(struct sk_buff **pskb)
{
	static u8 b[2 + 2048];
	struct sk_buff *skb = *pskb;
	struct card *c = rcu_dereference(skb->dev->rx_handler_data);
	int i;

	if (skb->protocol == htons(ETH_P_PAE)) {
		skb = skb_share_check(skb, GFP_ATOMIC);
		if (!skb)
			return RX_HANDLER_CONSUMED;
		if (skb_linearize(skb)) {
			kfree_skb(skb);
			return RX_HANDLER_CONSUMED;
		}
		skb_queue_tail(&c->eapol, skb);
		wake();
		return RX_HANDLER_CONSUMED;
	}
	for (i = 0; i < MAX_CARDS && cards[i] != c; i++)
		;
	if (skb->len + ETH_HLEN <= 2048 && skb_mac_header_was_set(skb)) {
		b[0] = 'F';
		b[1] = i;
		memcpy(b + 2, skb_mac_header(skb), ETH_HLEN);
		if (!skb_copy_bits(skb, 0, b + 2 + ETH_HLEN, skb->len))
			os_write_file(net_fd, b, 2 + ETH_HLEN + skb->len);
	}
	kfree_skb(skb);
	return RX_HANDLER_CONSUMED;
}

static void to_card(const u8 *b, int n)
{
	struct card *c = b[0] < MAX_CARDS ? cards[b[0]] : NULL;
	struct sk_buff *skb;

	b++, n--;
	if (!c || !c->dev || !c->link || n < ETH_HLEN || n > ETH_FRAME_LEN + 4)
		return;
	skb = netdev_alloc_skb(c->dev, n + LL_RESERVED_SPACE(c->dev) + 64);
	if (!skb)
		return;
	skb_reserve(skb, LL_RESERVED_SPACE(c->dev));
	skb_put_data(skb, b, n);
	skb_reset_mac_header(skb);
	skb_set_network_header(skb, ETH_HLEN);
	skb->protocol = eth_hdr(skb)->h_proto;
	dev_queue_xmit(skb);
}

static void from_host(struct tasklet_struct *t)
{
	static u8 b[2100];
	int n;

	while ((n = os_read_file(net_fd, b, sizeof(b) - 1)) > 0) {
		if (b[0] == 'F' && n > 2)
			to_card(b + 1, n - 1);
		else if (b[0] == 'T') {
			struct sk_buff *skb = alloc_skb(n, GFP_ATOMIC);

			if (!skb)
				continue;
			skb_put_data(skb, b + 1, n - 1);
			skb_put_u8(skb, 0);
			skb_queue_tail(&commands, skb);
			wake();
		}
	}
	if (n == 0) {
		pr_info("osu: closed by the host\n");
		off = true;
		wake();
	}
}
static DECLARE_TASKLET(host_tasklet, from_host);

static irqreturn_t host_irq(int irq, void *data)
{
	tasklet_schedule(&host_tasklet);
	return IRQ_HANDLED;
}

/* ---- keys ---- */

static void make_pmk(struct known *k)
{
	struct hmac_sha1_key key;
	u8 u[SHA1_DIGEST_SIZE], t[40], salt[36];
	int i, j, b;

	if (k->ready || !k->pass[0])
		return;
	if (strlen(k->pass) == 64 && !hex2bin(k->pmk, k->pass, 32)) {
		k->ready = true;
		return;
	}
	hmac_sha1_preparekey(&key, k->pass, strlen(k->pass));
	memcpy(salt, k->ssid, k->len);
	for (b = 0; b < 2; b++) {
		put_unaligned_be32(b + 1, salt + k->len);
		hmac_sha1(&key, salt, k->len + 4, u);
		memcpy(t + b * 20, u, 20);
		for (i = 1; i < 4096; i++) {
			hmac_sha1(&key, u, 20, u);
			for (j = 0; j < 20; j++)
				t[b * 20 + j] ^= u[j];
			if (!(i & 255))
				cond_resched();
		}
	}
	memcpy(k->pmk, t, 32);
	memzero_explicit(&key, sizeof(key));
	memzero_explicit(t, sizeof(t));
	k->ready = true;
}

static void make_ptk(struct card *c)
{
	static const char label[] = "Pairwise key expansion";
	const u8 *aa = c->bssid, *sa = c->dev->dev_addr;
	bool ma = memcmp(aa, sa, 6) < 0, mn = memcmp(c->anonce, c->snonce, 32) < 0;
	u8 d[76], out[64], le[2], n;
	int i;

	memcpy(d, ma ? aa : sa, 6);
	memcpy(d + 6, ma ? sa : aa, 6);
	memcpy(d + 12, mn ? c->anonce : c->snonce, 32);
	memcpy(d + 44, mn ? c->snonce : c->anonce, 32);
	if (c->sha256) {
		for (i = 0; i < 2; i++) {
			struct hmac_sha256_ctx x;

			hmac_sha256_init_usingrawkey(&x, c->pmk, 32);
			put_unaligned_le16(i + 1, le);
			hmac_sha256_update(&x, le, 2);
			hmac_sha256_update(&x, label, sizeof(label) - 1);
			hmac_sha256_update(&x, d, sizeof(d));
			put_unaligned_le16(384, le);
			hmac_sha256_update(&x, le, 2);
			hmac_sha256_final(&x, out + i * 32);
		}
	} else {
		for (i = 0; i < 3; i++) {
			struct hmac_sha1_ctx x;

			hmac_sha1_init_usingrawkey(&x, c->pmk, 32);
			hmac_sha1_update(&x, label, sizeof(label));	/* with its zero */
			hmac_sha1_update(&x, d, sizeof(d));
			n = i;
			hmac_sha1_update(&x, &n, 1);
			hmac_sha1_final(&x, out + i * 20);
		}
	}
	memcpy(c->ptk, out, 48);
	memzero_explicit(out, sizeof(out));
}

static int key_mic(struct card *c, const u8 *d, int len, u8 *mic)
{
	struct crypto_shash *h;
	int err;

	if (!c->sha256) {
		u8 full[20];

		hmac_sha1_usingrawkey(c->ptk, 16, d, len, full);
		memcpy(mic, full, 16);
		return 0;
	}
	h = crypto_alloc_shash("cmac(aes)", 0, 0);
	if (IS_ERR(h))
		return PTR_ERR(h);
	err = crypto_shash_setkey(h, c->ptk, 16) ?: crypto_shash_tfm_digest(h, d, len, mic);
	crypto_free_shash(h);
	return err;
}

/* RFC 3394; `d` becomes the plain data, 8 bytes shorter. */
static int key_unwrap(const u8 *kek, u8 *d, int len)
{
	struct crypto_aes_ctx x;
	u8 b[16], a[8];
	int n = len / 8 - 1, i, j;

	if (len < 24 || len & 7 || aes_expandkey(&x, kek, 16))
		return -EINVAL;
	memcpy(a, d, 8);
	memmove(d, d + 8, n * 8);
	for (j = 5; j >= 0; j--)
		for (i = n; i > 0; i--) {
			u32 t = n * j + i;

			memcpy(b, a, 8);
			put_unaligned_be32(get_unaligned_be32(b + 4) ^ t, b + 4);
			memcpy(b + 8, d + (i - 1) * 8, 8);
			aes_decrypt(&x, b, b);
			memcpy(a, b, 8);
			memcpy(d + (i - 1) * 8, b + 8, 8);
		}
	memzero_explicit(&x, sizeof(x));
	for (i = 0; i < 8; i++)
		if (a[i] != 0xA6)
			return -EBADMSG;
	return n * 8;
}

/* The next message on the wire is the whole Ethernet frame. */
static void send_key(struct card *c, u16 info, const struct eapol_key *in, const u8 *nonce,
		     const u8 *data, int n)
{
	int len = sizeof(struct eapol_key) + n;
	struct eapol_key *k;
	struct sk_buff *skb;
	struct ethhdr *e;

	skb = netdev_alloc_skb(c->dev, ETH_HLEN + len + LL_RESERVED_SPACE(c->dev) + 64);
	if (!skb)
		return;
	skb_reserve(skb, LL_RESERVED_SPACE(c->dev));
	e = skb_put_zero(skb, ETH_HLEN);
	memcpy(e->h_dest, c->bssid, ETH_ALEN);
	memcpy(e->h_source, c->dev->dev_addr, ETH_ALEN);
	e->h_proto = htons(ETH_P_PAE);
	k = skb_put_zero(skb, len);
	k->ver = 1;
	k->type = 3;
	k->len = htons(len - 4);
	k->desc = in->desc;
	k->info = htons(info | K_MIC | (ntohs(in->info) & 7));
	memcpy(k->replay, in->replay, 8);
	if (nonce)
		memcpy(k->nonce, nonce, 32);
	k->data_len = htons(n);
	memcpy(k->data, data, n);
	if (key_mic(c, (u8 *)k, len, k->mic)) {
		kfree_skb(skb);
		return;
	}
	skb_reset_mac_header(skb);
	skb_set_network_header(skb, ETH_HLEN);
	skb->protocol = htons(ETH_P_PAE);
	skb->priority = 7;
	dev_queue_xmit(skb);
}

static int add_key(struct card *c, int idx, bool pair, u32 cipher, const u8 *key, int len,
		   const u8 *seq, int seq_len)
{
	struct wiphy *w = c->dev->ieee80211_ptr->wiphy;
	struct key_params p = {
		.key = key, .key_len = len, .seq = seq, .seq_len = seq_len, .cipher = cipher,
	};
	int err;

	wiphy_lock(w);
	err = rdev_add_key(wiphy_to_rdev(w), c->dev, -1, idx, pair, pair ? c->bssid : NULL, &p);
	wiphy_unlock(w);
	if (err)
		pr_err("osu: key %d (%08x): %d\n", idx, cipher, err);
	return err;
}

/* Group keys carried by message 3 and by the group handshake. */
static int group_keys(struct card *c, const u8 *d, int n, const u8 *rsc)
{
	int found = -ENOENT;

	while (n >= 2) {
		int l = d[1];
		const u8 *v = d + 2;

		if (d[0] == 0xDD && l == 0)
			break;			/* padding */
		if (l + 2 > n)
			return -EINVAL;
		if (d[0] == WLAN_EID_VENDOR_SPECIFIC && l >= 6 + 5 && !memcmp(v, "\x00\x0f\xac\x01", 4)) {
			u8 key[32];
			int kl = l - 6;

			if (kl > 32)
				return -EINVAL;
			memcpy(key, v + 6, kl);
			if (c->rsn.group == WLAN_CIPHER_SUITE_TKIP && kl == 32) {
				/* receive and transmit MIC keys are seen from the other side */
				memcpy(key + 16, v + 6 + 24, 8);
				memcpy(key + 24, v + 6 + 16, 8);
			}
			found = add_key(c, v[4] & 3, false, c->rsn.group, key, kl, rsc, 6);
			memzero_explicit(key, sizeof(key));
			if (found)
				return found;
		} else if (d[0] == WLAN_EID_VENDOR_SPECIFIC && l == 4 + 8 + 16 && c->mfp &&
			   !memcmp(v, "\x00\x0f\xac\x09", 4)) {
			add_key(c, get_unaligned_le16(v + 4), false, WLAN_CIPHER_SUITE_AES_CMAC,
				v + 12, 16, v + 6, 6);
		}
		d += l + 2;
		n -= l + 2;
	}
	return found;
}

static void open_port(struct card *c)
{
	struct wiphy *w = c->dev->ieee80211_ptr->wiphy;
	struct station_parameters p = {
		.sta_flags_mask = BIT(NL80211_STA_FLAG_AUTHORIZED),
		.sta_flags_set = BIT(NL80211_STA_FLAG_AUTHORIZED),
		.listen_interval = -1,
		.support_p2p_ps = -1,
		.link_sta_params.link_id = -1,
	};
	int err = 0;

	wiphy_lock(w);
	if (wiphy_to_rdev(w)->ops->change_station)
		err = rdev_change_station(wiphy_to_rdev(w), c->dev, c->bssid, &p);
	wiphy_unlock(w);
	if (err)
		pr_err("osu: port: %d\n", err);
}

static void leave(struct card *c)
{
	struct wiphy *w = c->dev->ieee80211_ptr->wiphy;

	wiphy_lock(w);
	cfg80211_disconnect(wiphy_to_rdev(w), c->dev, WLAN_REASON_DEAUTH_LEAVING, false);
	wiphy_unlock(w);
	kfree_sensitive(c->sae);
	c->sae = NULL;
	skb_queue_purge(&c->auth);
	c->link = false;
	c->state = S_IDLE;
	c->since = jiffies;
	skb_queue_purge(&c->eapol);
}

static void news(struct card *c, const char *what)
{
	int i;

	for (i = 0; cards[i] != c; i++)
		;
	tell("stato\t%d\t%s\t%*phN\t%d", i, what, c->net.len, c->net.ssid, c->freq);
}

static void linked(struct card *c)
{
	c->state = S_UP;
	c->link = true;
	c->since = jiffies;
	news(c, "collegata");
	/* the host remembers it, and only ever sees the derived key */
	/* WPA3 has no derived key that is good for the next time: only the password is */
	if (c->wpa3)
		tell("chiave\t%*phN\twpa3=%*phN", c->net.len, c->net.ssid, (int)strlen(c->net.pass),
		     c->net.pass);
	else
		tell("chiave\t%*phN\t%*phN", c->net.len, c->net.ssid, c->net.pass[0] ? 32 : 0,
		     c->net.pmk);
	if (only_set) {
		remember(&only);
		only_set = false;
	}
}

static void eapol(struct card *c, struct sk_buff *skb)
{
	struct eapol_key *k = (void *)skb->data;
	int len, n;
	u16 info;
	u8 mic[16], got[16];

	if (skb->len < sizeof(*k) || k->type != 3 || c->state < S_JOIN || !c->net.ready ||
	    !ether_addr_equal(eth_hdr(skb)->h_source, c->bssid))
		return;
	len = ntohs(k->len) + 4;
	n = ntohs(k->data_len);
	info = ntohs(k->info);
	if (len > skb->len || sizeof(*k) + n > len || !(info & K_ACK))
		return;
	if ((info & K_PAIR) && !(info & K_MIC)) {		/* message 1 */
		if (c->installed)
			return;		/* keys already in use are never made again from here */
		memcpy(c->anonce, k->nonce, 32);
		get_random_bytes(c->snonce, 32);
		make_ptk(c);
		c->got1 = true;
		if (c->state == S_JOIN)
			c->state = S_KEYS;
		send_key(c, K_PAIR, k, c->snonce, c->ie, c->ie_len);
		return;
	}
	if (!c->got1 || !(info & K_MIC))
		return;
	memcpy(got, k->mic, 16);
	memset(k->mic, 0, 16);
	if (key_mic(c, skb->data, len, mic) || crypto_memneq(mic, got, 16)) {
		pr_warn("osu: message with a wrong code\n");
		return;
	}
	if (c->got3 && memcmp(k->replay, c->replay, 8) <= 0)
		return;
	if (info & K_ENC) {
		n = key_unwrap(c->ptk + 16, k->data, n);
		if (n < 0)
			return;
	}
	if (info & K_PAIR) {					/* message 3 */
		if (memcmp(k->nonce, c->anonce, 32) || n < c->ap_ie_len ||
		    memcmp(k->data, c->ap_ie, c->ap_ie_len)) {
			pr_warn("osu: the access point contradicts itself\n");
			leave(c);
			return;
		}
		memcpy(c->replay, k->replay, 8);
		send_key(c, K_PAIR | K_SECURE, k, NULL, NULL, 0);
		if (c->got3)
			return;		/* repeated: answered, but the key counters stay */
		c->got3 = true;
		msleep(20);		/* message 4 travels in the clear */
		if (add_key(c, 0, true, WLAN_CIPHER_SUITE_CCMP, c->ptk + 32, 16, NULL, 0) ||
		    group_keys(c, k->data, n, k->rsc)) {
			leave(c);
			return;
		}
		c->installed = true;
		open_port(c);
		linked(c);
	} else if (c->installed) {				/* new group key */
		memcpy(c->replay, k->replay, 8);
		group_keys(c, k->data, n, k->rsc);
		send_key(c, K_SECURE, k, NULL, NULL, 0);
	}
}

/* ---- networks ---- */

static bool parse_rsn(const u8 *e, struct rsn *r)
{
	int n = e[1], i, k;
	const u8 *p = e + 2, *end = p + n;

	memset(r, 0, sizeof(*r));
	if (n < 8 || get_unaligned_le16(p) != 1)
		return false;
	r->group = get_unaligned_be32(p + 2);
	p += 6;
	k = get_unaligned_le16(p);
	p += 2;
	if (p + k * 4 + 2 > end)
		return false;
	for (i = 0; i < k; i++, p += 4)
		r->ccmp |= get_unaligned_be32(p) == WLAN_CIPHER_SUITE_CCMP;
	k = get_unaligned_le16(p);
	p += 2;
	if (p + k * 4 > end)
		return false;
	for (i = 0; i < k; i++, p += 4)
		switch (get_unaligned_be32(p)) {
		case WLAN_AKM_SUITE_PSK: r->psk = true; break;
		case WLAN_AKM_SUITE_PSK_SHA256: r->psk256 = true; break;
		case WLAN_AKM_SUITE_SAE: r->sae = true; break;
		case WLAN_AKM_SUITE_8021X:
		case WLAN_AKM_SUITE_8021X_SHA256: r->eap = true; break;
		}
	if (p + 2 <= end)
		r->caps = get_unaligned_le16(p);
	return true;
}

/* What we can do with a network: 0 nothing, 1 open, 2 password. */
static int usable(const struct rsn *r, bool has_rsn, bool privacy, bool sae)
{
	if (!has_rsn)
		return privacy ? 0 : 1;
	if (r->ccmp && (r->psk || r->psk256 || (r->sae && sae)) &&
	    (r->group == WLAN_CIPHER_SUITE_CCMP || r->group == WLAN_CIPHER_SUITE_TKIP))
		return 2;
	return 0;
}

struct pick {
	struct card *c;
	int n;			/* card number, for the list */
	bool list;
	int best;
	struct ieee80211_channel *ch;
	struct known *k;
};

static bool is_bad(struct card *c, const u8 *b)
{
	int i;

	for (i = 0; i < ARRAY_SIZE(c->bad); i++)
		if (ether_addr_equal(c->bad[i].bssid, b) && time_before(jiffies, c->bad[i].until))
			return true;
	return false;
}

static void each_bss(struct wiphy *w, struct cfg80211_bss *b, void *data)
{
	struct pick *p = data;
	struct card *c = p->c;
	const struct cfg80211_bss_ies *ies = rcu_dereference(b->ies);
	const u8 *s = cfg80211_find_ie(WLAN_EID_SSID, ies->data, ies->len);
	const u8 *e = cfg80211_find_ie(WLAN_EID_RSN, ies->data, ies->len);
	const u8 *wpa = cfg80211_find_vendor_ie(WLAN_OUI_MICROSOFT, WLAN_OUI_TYPE_MICROSOFT_WPA,
						ies->data, ies->len);
	bool privacy = b->capability & WLAN_CAPABILITY_PRIVACY;
	int dbm = w->signal_type == CFG80211_SIGNAL_TYPE_MBM ? b->signal / 100 : b->signal / 2 - 100;
	int use, score, i;
	struct rsn r;

	if (!s || !s[1] || s[1] > 32 || !s[2])
		return;
	if (!(b->capability & WLAN_CAPABILITY_ESS))
		return;
	if (e && !parse_rsn(e, &r))
		return;
	/* cards that join by themselves must also know WPA3 */
	use = usable(&r, e, privacy, wiphy_to_rdev(w)->ops->auth ||
		     wiphy_ext_feature_isset(w, NL80211_EXT_FEATURE_SAE_OFFLOAD));
	if (p->list) {
		const char *t = !e ? wpa ? "wpa" : privacy ? "wep" : "aperta" :
				use ? r.psk || r.psk256 ? "wpa2" : "wpa3+" : r.sae ? "wpa3" : r.eap ? "impresa" : "altro";

		tell("rete\t%d\t%pM\t%d\t%d\t%s\t%*phN", p->n, b->bssid, b->channel->center_freq,
		     dbm, t, s[1], s + 2);
		return;
	}
	if (!use || is_bad(c, b->bssid))
		return;
	score = dbm + (b->channel->band != NL80211_BAND_2GHZ && dbm > -72 ? 12 : 0);
	if (score <= p->best)
		return;
	for (i = -1; i < MAX_KNOWN; i++) {
		struct known *k = i < 0 ? &only : &known[i];

		if (only_set ? i >= 0 : i < 0)
			continue;
		if (k->len != s[1] || memcmp(k->ssid, s + 2, k->len) || (use == 2) != !!k->pass[0])
			continue;
		if (use == 2 && !r.psk && !r.psk256 && strlen(k->pass) == 64)
			continue;	/* a WPA2 key is of no use for WPA3 */
		if (e && e[1] + 2 > sizeof(c->ap_ie))
			return;
		p->best = score;
		p->ch = b->channel;
		p->k = k;
		memcpy(c->bssid, b->bssid, ETH_ALEN);
		c->rsn = r;
		c->ap_ie_len = e ? e[1] + 2 : 0;
		memcpy(c->ap_ie, e, c->ap_ie_len);
		return;
	}
}

static int scan(struct card *c)
{
	struct wireless_dev *wdev = c->dev->ieee80211_ptr;
	struct wiphy *w = wdev->wiphy;
	struct cfg80211_registered_device *rdev = wiphy_to_rdev(w);
	struct cfg80211_scan_request_int *q;
	int n = ieee80211_get_num_supported_channels(w), i = 0, j, band, hidden = 0, err;
	struct cfg80211_ssid *ids;

	q = kzalloc(struct_size(q, req.channels, n) + 4 * sizeof(*ids), GFP_KERNEL);
	if (!q)
		return -ENOMEM;
	wiphy_lock(w);
	if (rdev->scan_req || rdev->scan_msg) {
		err = -EBUSY;
		goto out;
	}
	for (band = 0; band < NUM_NL80211_BANDS; band++) {
		struct ieee80211_supported_band *s = w->bands[band];

		if (!s || band == NL80211_BAND_60GHZ || band == NL80211_BAND_S1GHZ)
			continue;
		for (j = 0; j < s->n_channels; j++)
			if (!(s->channels[j].flags & IEEE80211_CHAN_DISABLED))
				q->req.channels[i++] = &s->channels[j];
		q->req.rates[band] = BIT(s->n_bitrates) - 1;
	}
	q->req.n_channels = i;
	ids = (void *)q + struct_size(q, req.channels, n);
	q->req.ssids = ids;
	hidden = 1;				/* the first is the wildcard */
	if (only_set && w->max_scan_ssids > 1) {
		memcpy(ids[1].ssid, only.ssid, only.len);
		ids[1].ssid_len = only.len;
		hidden++;
	}
	q->req.n_ssids = min_t(int, hidden, w->max_scan_ssids);
	eth_broadcast_addr(q->req.bssid);
	q->req.wdev = wdev;
	q->req.wiphy = w;
	q->req.scan_start = jiffies;
	rdev->scan_req = q;
	err = cfg80211_scan(rdev);
	if (err)
		rdev->scan_req = NULL;
	else {
		dev_hold(c->dev);
		q = NULL;
	}
out:
	wiphy_unlock(w);
	kfree(q);
	return err;
}

static bool scanning(struct card *c)
{
	struct wiphy *w = c->dev->ieee80211_ptr->wiphy;
	bool r;

	wiphy_lock(w);
	r = wiphy_to_rdev(w)->scan_req || wiphy_to_rdev(w)->scan_msg;
	wiphy_unlock(w);
	return r;
}

static void list(struct card *c, int n)
{
	struct pick p = { .c = c, .n = n, .list = true };

	tell("reti\t%d", n);
	cfg80211_bss_iter(c->dev->ieee80211_ptr->wiphy, NULL, each_bss, &p);
	tell("fine\t%d", n);
}

static u8 *suite(u8 *p, u32 v)
{
	put_unaligned_be32(v, p);
	return p + 4;
}

/* ---- WPA3: we speak with the access point before joining it ---- */

/* From cfg80211, for every authentication answer: see metti.sh. */
void osu_auth(struct net_device *dev, const u8 *buf, size_t len);
void osu_auth(struct net_device *dev, const u8 *buf, size_t len)
{
	const struct ieee80211_mgmt *m = (const void *)buf;
	struct sk_buff *skb;
	int i;

	for (i = 0; i < MAX_CARDS; i++) {
		if (!cards[i] || cards[i]->dev != dev || cards[i]->state != S_SAE ||
		    !ether_addr_equal(m->bssid, cards[i]->bssid))
			continue;
		skb = alloc_skb(len, GFP_ATOMIC);
		if (!skb)
			return;
		skb_put_data(skb, buf, len);
		skb_queue_tail(&cards[i]->auth, skb);
		wake();
	}
}

static struct cfg80211_bss *sae_bss(struct card *c)
{
	return cfg80211_get_bss(c->dev->ieee80211_ptr->wiphy, c->ch, c->bssid, c->net.ssid,
				c->net.len, IEEE80211_BSS_TYPE_ESS, IEEE80211_PRIVACY_ANY);
}

static int sae_send(struct card *c, bool confirm)
{
	struct wiphy *w = c->dev->ieee80211_ptr->wiphy;
	struct cfg80211_auth_request q = { .auth_type = NL80211_AUTHTYPE_SAE, .link_id = -1, .key_idx = -1 };
	u8 *d = kmalloc(SAE_ROOM, GFP_KERNEL);
	int err = -ENOENT;

	if (!d)
		return -ENOMEM;
	q.auth_data = d;
	q.auth_data_len = confirm ? osu_sae_confirm(c->sae, d) : osu_sae_commit(c->sae, d);
	q.bss = sae_bss(c);
	if (q.bss) {
		wiphy_lock(w);
		err = cfg80211_mlme_auth(wiphy_to_rdev(w), c->dev, &q);
		wiphy_unlock(w);
		cfg80211_put_bss(w, q.bss);
	}
	kfree(d);
	if (err)
		pr_err("osu: wpa3: %d\n", err);
	return err;
}

/* Both sides know the password: now the ordinary part. */
static int sae_join(struct card *c)
{
	struct wiphy *w = c->dev->ieee80211_ptr->wiphy;
	struct cfg80211_assoc_request q = { .link_id = -1, .ie = c->ie, .ie_len = c->ie_len, .use_mfp = true };
	int err = -ENOENT;

	q.crypto.control_port = true;
	q.crypto.control_port_ethertype = htons(ETH_P_PAE);
	q.crypto.wpa_versions = NL80211_WPA_VERSION_3;
	q.crypto.cipher_group = c->rsn.group;
	q.crypto.n_ciphers_pairwise = 1;
	q.crypto.ciphers_pairwise[0] = WLAN_CIPHER_SUITE_CCMP;
	q.crypto.n_akm_suites = 1;
	q.crypto.akm_suites[0] = WLAN_AKM_SUITE_SAE;
	q.bss = sae_bss(c);
	if (!q.bss)
		return err;
	wiphy_lock(w);
	err = cfg80211_mlme_assoc(wiphy_to_rdev(w), c->dev, &q, NULL);
	wiphy_unlock(w);
	cfg80211_put_bss(w, q.bss);
	return err;
}

/* 0 while it goes on, or why it ended. */
static const char *sae_step(struct card *c)
{
	const int head = offsetof(struct ieee80211_mgmt, u.auth.auth_transaction);
	struct sk_buff *skb;
	int r, err = 0;

	while (c->state == S_SAE && (skb = skb_dequeue(&c->auth))) {
		r = osu_sae_hear(c->sae, skb->data + head, (int)skb->len - head);
		kfree_skb(skb);
		if (r == -EACCES)
			return "password";
		if (r == SAE_AGAIN)
			err = sae_send(c, false);
		else if (r == SAE_CONFIRM)
			err = sae_send(c, true);
		else if (r == SAE_DONE) {
			memcpy(c->pmk, c->sae->pmk, 32);
			kfree_sensitive(c->sae);
			c->sae = NULL;
			c->state = S_JOIN;
			c->since = jiffies;
			err = sae_join(c);
		}
		if (r < 0 || err)
			return "rifiutata";
	}
	return NULL;
}

static bool join(struct card *c)
{
	struct wireless_dev *wdev = c->dev->ieee80211_ptr;
	struct pick p = { .c = c, .best = -1000 };
	struct cfg80211_connect_params q = { };
	struct wiphy *w = wdev->wiphy;
	u32 akm;
	u8 *e;
	int err;

	cfg80211_bss_iter(w, NULL, each_bss, &p);
	if (!p.k)
		return false;
	make_pmk(p.k);
	c->net = *p.k;
	c->freq = p.ch->center_freq;
	c->ch = p.ch;
	memcpy(c->pmk, c->net.pmk, 32);
	c->got1 = c->got3 = c->installed = c->sha256 = c->mfp = c->wpa3 = false;
	c->ie_len = 0;
	skb_queue_purge(&c->eapol);
	q.channel = p.ch;
	q.bssid = c->bssid;
	q.ssid = c->net.ssid;
	q.ssid_len = c->net.len;
	q.auth_type = NL80211_AUTHTYPE_AUTOMATIC;
	q.bg_scan_period = -1;
	q.crypto.control_port = true;
	q.crypto.control_port_ethertype = htons(ETH_P_PAE);
	if (c->net.pass[0]) {
		c->wpa3 = !c->rsn.psk && !c->rsn.psk256;
		c->mfp = c->rsn.caps & RSN_MFPR || c->wpa3;
		c->sha256 = !c->rsn.psk;
		akm = c->wpa3 ? WLAN_AKM_SUITE_SAE : c->sha256 ? WLAN_AKM_SUITE_PSK_SHA256 : WLAN_AKM_SUITE_PSK;
		e = c->ie;
		*e++ = WLAN_EID_RSN;
		e++;
		put_unaligned_le16(1, e);
		e = suite(e + 2, c->rsn.group);
		put_unaligned_le16(1, e);
		e = suite(e + 2, WLAN_CIPHER_SUITE_CCMP);
		put_unaligned_le16(1, e);
		e = suite(e + 2, akm);
		put_unaligned_le16(c->mfp ? RSN_MFPC | RSN_MFPR : 0, e);
		e += 2;
		if (c->mfp) {
			put_unaligned_le16(0, e);
			e = suite(e + 2, WLAN_CIPHER_SUITE_AES_CMAC);
		}
		c->ie_len = e - c->ie;
		c->ie[1] = c->ie_len - 2;
		q.ie = c->ie;
		q.ie_len = c->ie_len;
		q.privacy = true;
		q.mfp = c->mfp ? NL80211_MFP_REQUIRED : NL80211_MFP_NO;
		q.crypto.wpa_versions = NL80211_WPA_VERSION_2;
		q.crypto.cipher_group = c->rsn.group;
		q.crypto.n_ciphers_pairwise = 1;
		q.crypto.ciphers_pairwise[0] = WLAN_CIPHER_SUITE_CCMP;
		q.crypto.n_akm_suites = 1;
		q.crypto.akm_suites[0] = akm;
	}
	c->since = jiffies;
	news(c, "collego");
	if (c->wpa3 && wiphy_to_rdev(w)->ops->auth) {
		c->state = S_SAE;
		c->sae = kmalloc(sizeof(*c->sae), GFP_KERNEL);
		if (!c->sae || osu_sae_start(c->sae, c->net.pass, c->dev->dev_addr, c->bssid) ||
		    sae_send(c, false)) {
			leave(c);
			return false;
		}
		return true;
	}
	if (c->wpa3) {
		q.crypto.sae_pwd = c->net.pass;
		q.crypto.sae_pwd_len = strlen(c->net.pass);
		q.auth_type = NL80211_AUTHTYPE_SAE;
	}
	c->state = S_JOIN;
	wiphy_lock(w);
	err = cfg80211_connect(wiphy_to_rdev(w), c->dev, &q, NULL, NULL);
	wiphy_unlock(w);
	if (err) {
		pr_err("osu: join: %d\n", err);
		leave(c);
	}
	return !err;
}

static void failed(struct card *c, const char *why)
{
	int i, old = 0;

	for (i = 0; i < ARRAY_SIZE(c->bad); i++)
		if (time_before(c->bad[i].until, c->bad[old].until))
			old = i;
	memcpy(c->bad[old].bssid, c->bssid, ETH_ALEN);
	c->bad[old].until = jiffies + 20 * HZ;
	news(c, why);
	leave(c);
	if (!strcmp(why, "password"))
		only_set = false;		/* asking again would not help */
	c->next_scan = jiffies + 2 * HZ;
}

static void wifi_step(struct card *c, int n)
{
	struct wireless_dev *wdev = c->dev->ieee80211_ptr;
	bool want = only_set, connected;
	struct sk_buff *skb;
	int i;

	for (i = 0; i < MAX_KNOWN; i++)
		want |= !!known[i].len;

	while ((skb = skb_dequeue(&c->eapol))) {
		eapol(c, skb);
		kfree_skb(skb);
	}
	connected = wdev->connected;
	switch (c->state) {
	case S_IDLE:
		if ((want || c->wants_list) && time_after_eq(jiffies, c->next_scan)) {
			i = scan(c);
			if (i && i != -EBUSY)
				pr_err("osu: scan: %d\n", i);
			c->next_scan = jiffies + (i ? HZ : 15 * HZ);
			if (!i) {
				c->state = S_SCAN;
				c->since = jiffies;
			}
		}
		break;
	case S_SCAN:
		if (scanning(c) && time_before(jiffies, c->since + 20 * HZ))
			break;
		c->state = S_IDLE;
		list(c, n);
		c->wants_list = false;
		if (want && !join(c))
			news(c, "assente");
		break;
	case S_SAE: {
		const char *why = sae_step(c);

		/* after our proof, silence means that it did not convince */
		if (!why && time_after(jiffies, c->since + 8 * HZ))
			why = c->sae->half ? "password" : "rifiutata";
		if (why)
			failed(c, why);
		break;
	}
	case S_JOIN:
	case S_KEYS:
		if (connected && !c->net.pass[0]) {
			open_port(c);
			linked(c);
		} else if (time_after(jiffies, c->since + 12 * HZ) ||
			   (!connected && time_after(jiffies, c->since + (c->wpa3 ? 5 * HZ : HZ / 2)) &&
			    !wdev->u.client.ssid_len))
			/* our answer was refused: that is what a wrong password looks like */
			failed(c, c->got1 && !c->got3 ? "password" : "rifiutata");
		break;
	case S_UP:
		if (!connected) {
			news(c, "persa");
			leave(c);
			c->next_scan = jiffies;
		} else if (c->wants_list && time_after_eq(jiffies, c->next_scan)) {
			if (c->wants_list && !scan(c))
				c->next_scan = jiffies + 8 * HZ;
			else
				c->next_scan = jiffies + 2 * HZ;
		} else if (c->wants_list && !scanning(c)) {
			;
		}
		if (time_after(jiffies, c->last_news + 5 * HZ)) {
			struct station_info s = { };

			wiphy_lock(wdev->wiphy);
			if (connected && !rdev_get_station(wiphy_to_rdev(wdev->wiphy), c->dev,
							   c->bssid, &s) &&
			    s.filled & BIT_ULL(NL80211_STA_INFO_SIGNAL))
				tell("segnale\t%d\t%d\t%u", n, s.signal,
				     s.filled & BIT_ULL(NL80211_STA_INFO_TX_BITRATE) ?
				     cfg80211_calculate_bitrate(&s.txrate) / 10 : 0);
			cfg80211_sinfo_release_content(&s);
			wiphy_unlock(wdev->wiphy);
			c->last_news = jiffies;
		}
		break;
	}
}

/* ---- commands ---- */

static bool read_known(struct known *k, char *ssid, char *pass)
{
	int n = strlen(ssid) / 2;

	memset(k, 0, sizeof(*k));
	if (n < 1 || n > 32 || hex2bin(k->ssid, ssid, n))
		return false;
	k->len = n;
	/* "wpa3=" and the password in hexadecimal: what linked() gave us the last time */
	if (pass && !strncmp(pass, "wpa3=", 5) && strlen(pass) <= 5 + 2 * 63 && !hex2bin(k->pass, pass + 5, strlen(pass + 5) / 2))
		return true;
	memset(k->pass, 0, sizeof(k->pass));
	if (pass)
		strscpy(k->pass, pass, sizeof(k->pass));
	return true;
}

static void command(char *line)
{
	char *f[4] = { };
	struct card *c;
	int i, n = 0;

	while (n < 4 && (f[n] = strsep(&line, "\t")))
		n++;
	if (!strcmp(f[0], "cerca")) {
		for (i = 0; i < MAX_CARDS; i++)
			if (cards[i] && is_wifi(cards[i]->dev)) {
				cards[i]->wants_list = true;
				if (cards[i]->state == S_IDLE)
					cards[i]->next_scan = jiffies;
			}
	} else if (!strcmp(f[0], "nota") && f[1]) {		/* a network to join by itself */
		struct known k;

		if (!read_known(&k, f[1], f[2]))
			return;
		remember(&k);
	} else if (!strcmp(f[0], "unisciti") && f[1]) {		/* this one, now */
		if (!read_known(&only, f[1], f[2]))
			return;
		only_set = true;
again:
		for (i = 0; i < MAX_CARDS; i++) {
			c = cards[i];
			if (!c || !is_wifi(c->dev))
				continue;
			memset(c->bad, 0, sizeof(c->bad));
			if (c->state > S_SCAN)
				leave(c);
			c->next_scan = jiffies;
		}
	} else if (!strcmp(f[0], "lascia")) {			/* stay off until told otherwise */
		only_set = false;
		memset(known, 0, sizeof(known));
		goto again;
	} else if (!strcmp(f[0], "paese") && f[1] && strlen(f[1]) == 2)
		regulatory_hint_user(f[1], NL80211_USER_REG_HINT_USER);
	else if (!strcmp(f[0], "spegni"))
		off = true;
}

/* ---- cards ---- */

static void look_for_cards(void)
{
	struct net_device *d;
	struct card *c;
	int i, err;

	rtnl_lock();
again:
	for_each_netdev(&init_net, d) {
		if (d->type != ARPHRD_ETHER || (!d->dev.parent && !d->ieee80211_ptr) ||
		    (d->ieee80211_ptr && !is_wifi(d)))
			continue;
		if (solo_p && strcmp(solo_p, d->name))
			continue;
		for (i = 0; i < MAX_CARDS; i++)
			if (cards[i] && cards[i]->dev == d)
				break;
		if (i < MAX_CARDS)
			continue;
		for (i = 0; i < MAX_CARDS && cards[i]; i++)
			;
		if (i == MAX_CARDS || !(c = kzalloc(sizeof(*c), GFP_KERNEL)))
			break;
		c->dev = d;
		c->next_scan = jiffies;
		skb_queue_head_init(&c->eapol);
		skb_queue_head_init(&c->auth);
		d->wanted_features &= ~(NETIF_F_GRO | NETIF_F_LRO | NETIF_F_GRO_HW);
		netdev_update_features(d);
		err = netdev_rx_handler_register(d, from_card, c) ?: dev_open(d, NULL);
		cards[i] = c;
		pr_info("osu: %s: %d\n", d->name, err);
		tell("scheda\t%d\t%s\t%pM\t%s\t%d", i, d->ieee80211_ptr ? "wifi" : "cavo", d->dev_addr,
		     d->dev.parent && d->dev.parent->driver ? d->dev.parent->driver->name : "?", err);
		goto again;		/* the list may have changed meanwhile */
	}
	for (i = 0; i < MAX_CARDS; i++) {
		c = cards[i];
		if (!c || c->dev->ieee80211_ptr)
			continue;
		if (c->link != (netif_running(c->dev) && netif_carrier_ok(c->dev))) {
			struct ethtool_link_ksettings k;

			c->link = !c->link;
			if (!c->link || __ethtool_get_link_ksettings(c->dev, &k) ||
			    k.base.speed > 100000)
				k.base.speed = 0;
			tell("cavo\t%d\t%d\t%u", i, c->link, k.base.speed);
		}
	}
	rtnl_unlock();
}

void osu_pci_start(void);
#ifdef CONFIG_BT_HCIBTUSB
void osu_bt_start(void);
void osu_usb_start(void);
#else
static void osu_bt_start(void) { }
static void osu_usb_start(void) { }
#endif

static int osu_main(void *unused)
{
	unsigned long look = jiffies;
	struct sk_buff *skb;
	int i, err;

	net_fd = osu_open_net();
	if (net_fd < 0)
		return 0;
	skb_queue_head_init(&commands);
	err = um_request_irq(UM_IRQ_ALLOC, net_fd, IRQ_READ, host_irq, 0, "osu-rete", cards);
	if (err < 0)
		pr_err("osu: no interrupt: %d\n", err);
	tell("pronto\t1");
	osu_pci_start();
	osu_bt_start();
	osu_usb_start();
	tasklet_schedule(&host_tasklet);
	while (!off) {
		wait_event_timeout(wq, atomic_read(&kick), HZ / 10);
		atomic_set(&kick, 0);
		while ((skb = skb_dequeue(&commands))) {
			command(skb->data);
			kfree_skb(skb);
		}
		if (time_after_eq(jiffies, look)) {
			look_for_cards();
			look = jiffies + HZ / 2;
		}
		for (i = 0; i < MAX_CARDS; i++)
			if (cards[i] && is_wifi(cards[i]->dev))
				wifi_step(cards[i], i);
	}
	for (i = 0; i < MAX_CARDS; i++)
		if (cards[i] && is_wifi(cards[i]->dev))
			leave(cards[i]);
	rtnl_lock();
	for (i = 0; i < MAX_CARDS; i++)
		if (cards[i])
			dev_close(cards[i]->dev);
	rtnl_unlock();
	uml_exitcode = 0;
	kernel_power_off();
	return 0;
}

static int __init osu_init(void)
{
	int err;

	if (osu_fd >= 0) {
		init_mkdir("/lib", 0755);
		init_mkdir("/lib/firmware", 0755);
		err = init_mount("none", "/lib/firmware", "hostfs", SB_RDONLY, osu_firmware);
		if (err)
			pr_err("osu: firmware directory: %d\n", err);
	}
	kthread_run(osu_main, NULL, "osu");
	return 0;
}
late_initcall_sync(osu_init);
