// Gli appunti in comune: Android chiede al servizio vendor.waydroid.clipboard che cosa c'e' da incollare e
// gli dice che cosa e' stato copiato. Il testo sta in /dev/appunti, lo stesso di tutto Universal OS.
// Le classi sono quelle delle librerie delle immagini, dichiarate qui il minimo che serve: conta solo
// l'ordine delle funzioni virtuali e la forma dei dati.
#include <stddef.h>
#include <stdint.h>
extern "C" {
void *malloc(size_t); void free(void *); size_t strlen(const char *);
int open(const char *, int, ...); long read(int, void *, size_t); long write(int, const void *, size_t); int close(int);
}
void operator delete(void *p) noexcept { free(p); }
void *operator new(size_t n) { return malloc(n); }
extern "C" void __cxa_pure_virtual() { __builtin_trap(); }

namespace std { inline namespace __1 {
template <class T> struct char_traits; template <class T> struct allocator;
// Forma lunga: capienza con il bit basso acceso, lunghezza, dati.
template <class C, class T, class A> struct basic_string { size_t cap, len; const C *p; };
template <class R, class... A> struct callable;
template <class T> struct function;
template <class R, class... A> struct function<R(A...)> {
    alignas(16) char room[32];
    void **f;
    function(const function &); ~function();
    void operator()(A... a) const { ((R (*)(void *, A...))((void **)*f)[6])(f, a...); }
};
} }
using string = std::basic_string<char, std::char_traits<char>, std::allocator<char>>;

namespace android {
template <class T> struct sp { T *p; };
struct RefBase {
    RefBase();
    virtual ~RefBase();
    virtual void onFirstRef();
    virtual void onLastStrongRef(const void *);
    virtual bool onIncStrongAttempted(uint32_t, const void *);
    virtual void onLastWeakRef(const void *);
    void incStrong(const void *) const;
    void *refs;
};
namespace hardware {
struct hidl_string { const char *s; uint32_t n; bool owns; };
struct hidl_handle; struct hidl_death_recipient;
template <class T> struct hidl_vec; template <class T, size_t A, size_t... B> struct hidl_array;
// Risposta andata a buon fine: nessun codice, messaggio vuoto.
struct Good { uint64_t v[6]; Good() : v{} {} Good(const Good &); ~Good() {} };
template <class T> struct Return : Good {};
void configureRpcThreadpool(size_t, bool);
void joinRpcThreadpool();
}
namespace hidl { namespace base { namespace V1_0 {
using namespace hardware;
struct DebugInfo;
struct IBase : virtual RefBase {
    virtual bool isRemote() const { return false; }
    virtual Return<void> interfaceChain(std::function<void(const hidl_vec<hidl_string> &)>) = 0;
    virtual Return<void> debug(const hidl_handle &, const hidl_vec<hidl_string> &) = 0;
    virtual Return<void> interfaceDescriptor(std::function<void(const hidl_string &)>) = 0;
    virtual Return<void> getHashChain(std::function<void(const hidl_vec<hidl_array<unsigned char, 32>> &)>) = 0;
    virtual Return<void> setHALInstrumentation() = 0;
    virtual Return<bool> linkToDeath(const sp<hidl_death_recipient> &, uint64_t) = 0;
    virtual Return<void> ping() = 0;
    virtual Return<void> getDebugInfo(std::function<void(const DebugInfo &)>) = 0;
    virtual Return<void> notifySyspropsChanged() = 0;
    virtual Return<bool> unlinkToDeath(const sp<hidl_death_recipient> &) = 0;
};
} } }
}
using namespace android;
using namespace android::hardware;

namespace vendor { namespace waydroid { namespace clipboard { namespace V1_0 {
struct IWaydroidClipboard : hidl::base::V1_0::IBase {
    bool isRemote() const override { return false; }
    virtual Return<void> sendClipboardData(const hidl_string &) = 0;
    virtual Return<void> getClipboardData(std::function<void(const hidl_string &)>) = 0;
    Return<void> interfaceChain(std::function<void(const hidl_vec<hidl_string> &)>) override;
    Return<void> debug(const hidl_handle &, const hidl_vec<hidl_string> &) override;
    Return<void> interfaceDescriptor(std::function<void(const hidl_string &)>) override;
    Return<void> getHashChain(std::function<void(const hidl_vec<hidl_array<unsigned char, 32>> &)>) override;
    Return<void> setHALInstrumentation() override;
    Return<bool> linkToDeath(const sp<hidl_death_recipient> &, uint64_t) override;
    Return<void> ping() override;
    Return<void> getDebugInfo(std::function<void(const hidl::base::V1_0::DebugInfo &)>) override;
    Return<void> notifySyspropsChanged() override;
    Return<bool> unlinkToDeath(const sp<hidl_death_recipient> &) override;
    int registerAsService(const string &);
};
} } } }

static const size_t MAX = 256 << 10;   // quanto passa in un messaggio fra i programmi di Android
struct Appunti final : vendor::waydroid::clipboard::V1_0::IWaydroidClipboard {
    Return<void> sendClipboardData(const hidl_string &t) override {
        int f = open("/dev/appunti", 1);
        if (f >= 0) { write(f, t.s, t.n); close(f); }
        return {};
    }
    Return<void> getClipboardData(std::function<void(const hidl_string &)> give) override {
        char *b = (char *)malloc(MAX + 1);
        long n = 0, k;
        int f = open("/dev/appunti", 0);
        if (f >= 0) {
            while (n < (long)MAX && (k = read(f, b + n, MAX - n)) > 0) n += k;
            close(f);
        }
        b[n] = 0;
        give(hidl_string{b, (uint32_t)n, false});
        free(b);
        return {};
    }
};

extern "C" int main() {
    configureRpcThreadpool(1, true);
    Appunti *a = new Appunti;
    a->incStrong(a);
    int r = a->registerAsService(string{17, 7, "default"});
    if (r) return 1;
    joinRpcThreadpool();
    return 1;
}
