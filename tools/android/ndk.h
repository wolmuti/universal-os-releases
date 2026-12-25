// Le poche funzioni pubbliche dell'NDK di Android che usiamo, dichiarate a mano.
#pragma once
#include <stddef.h>
#include <stdint.h>
typedef struct AIBinder AIBinder;
typedef struct AIBinder_Class AIBinder_Class;
typedef struct AParcel AParcel;
typedef struct AStatus AStatus;
enum { STATUS_UNKNOWN_TRANSACTION = -74 };
extern AIBinder_Class *AIBinder_Class_define(const char *, void *(*)(void *), void (*)(void *), int (*)(AIBinder *, unsigned, const AParcel *, AParcel *));
extern AIBinder *AIBinder_new(const AIBinder_Class *, void *);
extern AStatus *AStatus_newOk(void);
extern void AStatus_delete(AStatus *);
extern int AParcel_writeStatusHeader(AParcel *, const AStatus *);
extern int AParcel_writeBool(AParcel *, _Bool);
extern int AServiceManager_addService(AIBinder *, const char *);
extern void ABinderProcess_setThreadPoolMaxThreadCount(uint32_t);
extern void ABinderProcess_startThreadPool(void);
extern void ABinderProcess_joinThreadPool(void);
extern int __android_log_print(int, const char *, const char *, ...);
