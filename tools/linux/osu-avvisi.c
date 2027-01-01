// osu-avvisi: il servizio "org.freedesktop.Notifications" della sessione. Ogni avviso che un programma
// Linux manda al desktop (Firefox, Evolution, notify-send...) finisce in /dev/avviso: Wolmuti OS lo mostra
// in alto e lo tiene nel centro notifiche. La libreria D-Bus si carica quando parte, cosi' per compilare
// non servono le sue intestazioni.
#include <dlfcn.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

typedef struct { long long a[16]; } It;   // spazio per un DBusMessageIter
typedef struct { long long a[8]; } Err;   // spazio per un DBusError
#define F(tipo, nome, ...) static tipo (*nome)(__VA_ARGS__)
F(void, dbus_error_init, Err *);
F(void *, dbus_bus_get, int, Err *);
F(int, dbus_bus_request_name, void *, const char *, unsigned, Err *);
F(int, dbus_connection_read_write, void *, int);
F(void *, dbus_connection_pop_message, void *);
F(int, dbus_connection_send, void *, void *, unsigned *);
F(void, dbus_connection_flush, void *);
F(int, dbus_message_is_method_call, void *, const char *, const char *);
F(int, dbus_message_get_no_reply, void *);
F(int, dbus_message_get_type, void *);
F(void *, dbus_message_new_method_return, void *);
F(void *, dbus_message_new_error, void *, const char *, const char *);
F(void, dbus_message_unref, void *);
F(int, dbus_message_iter_init, void *, It *);
F(int, dbus_message_iter_get_arg_type, It *);
F(void, dbus_message_iter_get_basic, It *, void *);
F(int, dbus_message_iter_next, It *);
F(void, dbus_message_iter_init_append, void *, It *);
F(int, dbus_message_iter_append_basic, It *, int, const void *);
F(int, dbus_message_iter_open_container, It *, int, const char *, It *);
F(int, dbus_message_iter_close_container, It *, It *);

static int carica(void) {
    void *l = dlopen("libdbus-1.so.3", RTLD_NOW);
    if (!l) return 0;
#define S(nome) if (!(nome = dlsym(l, #nome))) return 0
    S(dbus_error_init); S(dbus_bus_get); S(dbus_bus_request_name); S(dbus_connection_read_write);
    S(dbus_connection_pop_message); S(dbus_connection_send); S(dbus_connection_flush);
    S(dbus_message_is_method_call); S(dbus_message_get_no_reply); S(dbus_message_get_type);
    S(dbus_message_new_method_return); S(dbus_message_new_error); S(dbus_message_unref);
    S(dbus_message_iter_init); S(dbus_message_iter_get_arg_type); S(dbus_message_iter_get_basic);
    S(dbus_message_iter_next); S(dbus_message_iter_init_append); S(dbus_message_iter_append_basic);
    S(dbus_message_iter_open_container); S(dbus_message_iter_close_container);
    return 1;
}

// Il testo puo' avere un po' di marcatura (<b>, <i>, <a href=...>): si toglie, e gli a capo diventano spazi.
static void pulito(char *d, size_t n, const char *s) {
    size_t k = 0; int dentro = 0;
    for (; *s && k + 1 < n; s++) {
        if (*s == '<') dentro = 1;
        else if (*s == '>' && dentro) dentro = 0;
        else if (!dentro) d[k++] = (*s == '\n' || *s == '\r' || *s == '\t' || *s == 1) ? ' ' : *s;
    }
    d[k] = 0;
}

// A Wolmuti OS: \1 chi manda \1 testo.
static void manda(const char *chi, const char *titolo, const char *corpo) {
    char t[160], c[240], r[480];
    pulito(t, sizeof t, titolo); pulito(c, sizeof c, corpo);
    char da[48]; pulito(da, sizeof da, chi);
    int n = snprintf(r, sizeof r, "\1%s\1%s%s%s", da, t, *t && *c ? ": " : "", c);
    int fd = open("/dev/avviso", O_WRONLY);
    if (fd < 0) return;
    if (write(fd, r, n) < 0) {}
    close(fd);
}

int main(void) {
    const char *I = "org.freedesktop.Notifications";
    Err e; unsigned numero = 0;
    if (!carica()) return 1;
    dbus_error_init(&e);
    void *c = dbus_bus_get(0, &e);
    if (!c) return 1;
    // 4 = senza mettersi in coda: se un altro ha gia' il nome, ci pensa lui.
    if (dbus_bus_request_name(c, I, 4, &e) != 1) return 1;
    while (dbus_connection_read_write(c, -1)) {
        void *m;
        while ((m = dbus_connection_pop_message(c))) {
            void *r = 0; It i, j;
            if (dbus_message_is_method_call(m, I, "Notify")) {
                const char *s[4] = { "", "", "", "" }; int k = 0;
                unsigned vecchio = 0;
                // app_name, replaces_id, app_icon, summary, body: il resto (azioni, durata) non serve.
                if (dbus_message_iter_init(m, &i)) do {
                    int t = dbus_message_iter_get_arg_type(&i);
                    if (t == 's' && k < 4) dbus_message_iter_get_basic(&i, &s[k++]);
                    else if (t == 'u' && k == 1) dbus_message_iter_get_basic(&i, &vecchio);
                    else if (t != 'u') break;
                } while (k < 4 && dbus_message_iter_next(&i));
                manda(s[0], s[2], s[3]);
                unsigned id = vecchio ? vecchio : ++numero;
                r = dbus_message_new_method_return(m);
                dbus_message_iter_init_append(r, &i);
                dbus_message_iter_append_basic(&i, 'u', &id);
            } else if (dbus_message_is_method_call(m, I, "GetCapabilities")) {
                const char *v = "body";
                r = dbus_message_new_method_return(m);
                dbus_message_iter_init_append(r, &i);
                dbus_message_iter_open_container(&i, 'a', "s", &j);
                dbus_message_iter_append_basic(&j, 's', &v);
                dbus_message_iter_close_container(&i, &j);
            } else if (dbus_message_is_method_call(m, I, "GetServerInformation")) {
                const char *v[4] = { "Wolmuti OS", "Wolmuti", "2.0", "1.2" };
                r = dbus_message_new_method_return(m);
                dbus_message_iter_init_append(r, &i);
                for (int k = 0; k < 4; k++) dbus_message_iter_append_basic(&i, 's', &v[k]);
            } else if (dbus_message_is_method_call(m, I, "CloseNotification")) {
                r = dbus_message_new_method_return(m);
            } else if (dbus_message_get_type(m) == 1) {   // una chiamata che non conosciamo
                r = dbus_message_new_error(m, "org.freedesktop.DBus.Error.UnknownMethod", "Non previsto");
            }
            if (r) {
                if (!dbus_message_get_no_reply(m)) dbus_connection_send(c, r, 0);
                dbus_message_unref(r);
                dbus_connection_flush(c);
            }
            dbus_message_unref(m);
        }
    }
    return 0;
}
