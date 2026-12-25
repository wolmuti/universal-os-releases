// Servizi multimediali a 64 bit al posto di mediaserver, che nelle immagini esiste solo a 32.
//   media.resource_manager: conta i decodificatori aperti; qui sono tutti programmi, quindi dice sempre di si'.
#include "ndk.h"

static void *vuoto_crea(void *a) { return a; }
static void vuoto_via(void *a) { (void)a; }

// IResourceManagerService (AIDL): solo reclaimResource (5) restituisce qualcosa.
static int gestore(AIBinder *b, unsigned c, const AParcel *in, AParcel *out) {
    (void)b; (void)in;
    if (c < 1 || c > 9) return STATUS_UNKNOWN_TRANSACTION;
    AStatus *s = AStatus_newOk();
    int r = AParcel_writeStatusHeader(out, s);
    AStatus_delete(s);
    if (!r && c == 5) r = AParcel_writeBool(out, 0);
    return r;
}

int main(void) {
    ABinderProcess_setThreadPoolMaxThreadCount(4);
    AIBinder_Class *k = AIBinder_Class_define("android.media.IResourceManagerService", vuoto_crea, vuoto_via, gestore);
    int r = AServiceManager_addService(AIBinder_new(k, 0), "media.resource_manager");
    if (r) __android_log_print(6, "osu-media", "media.resource_manager: %d", r);
    ABinderProcess_startThreadPool();
    ABinderProcess_joinThreadPool();
    return 1;
}
