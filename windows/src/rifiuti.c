// Servizi chiesti dai programmi recenti che qui non esistono: chi li chiede riceve la risposta di un Windows che
// non li ha. Senza le intestazioni di Windows, come assenti.c: contano solo il nome e quanti argomenti togliere dalla pila.
void __stdcall SetLastError(unsigned long);
typedef void *V;
// Sicurezza di Windows (SSPI): la tabella c'e', ogni voce risponde "non disponibile".
#define SSP(N, ...) static long __stdcall ssp##N(__VA_ARGS__) { return 0x80090302; }
 SSP(1, V a) SSP(2, V a, V b) SSP(3, V a, V b, V c) SSP(4, V a, V b, V c, V d) SSP(8, V a, V b, V c, V d, V e, V f, V g, V h) SSP(9, V a, V b, V c, V d, V e, V f, V g, V h, V i) SSP(12, V a, V b, V c, V d, V e, V f, V g, V h, V i, V j, V k, V l)
static const struct { __UINTPTR_TYPE__ ver; void *f[27]; } sspi = { 4, { ssp2, ssp3, ssp9, ssp1, 0, ssp12, ssp9, ssp2, ssp1, ssp2, ssp3, ssp1, ssp1, ssp4, ssp4, ssp1, ssp2, 0, 0, ssp4, ssp4, ssp8, 0, ssp2, ssp4, ssp4, ssp4 } };
const void *__stdcall InitSecurityInterfaceA(void) { return &sspi; } const void *__stdcall InitSecurityInterfaceW(void) { return &sspi; }
#define NO(F, E, ...) __INTPTR_TYPE__ __stdcall F(__VA_ARGS__) { SetLastError(E); return 0; }
#define DICE(F, R, ...) __INTPTR_TYPE__ __stdcall F(__VA_ARGS__) { return (__INTPTR_TYPE__)(int)(R); }
DICE(AcquireCredentialsHandleA, 0x80090302, V a, V b, V c, V d, V e, V f, V g, V h, V i) DICE(InitializeSecurityContextA, 0x80090302, V a, V b, V c, V d, V e, V f, V g, V h, V i, V j, V k, V l) DICE(DeleteSecurityContext, 0x80090302, V a) DICE(FreeCredentialsHandle, 0x80090302, V a) DICE(FreeContextBuffer, 0, V a)
// Il gestore dei servizi risponde "accesso negato" (misc.c): qui solo quello che servirebbe dopo.
NO(ChangeServiceConfigW, 5, V a, V b, V c, V d, V e, V f, V g, V h, V i, V j, V k) NO(ChangeServiceConfig2W, 5, V a, V b, V c) NO(ControlService, 5, V a, V b, V c) NO(CreateServiceW, 5, V a, V b, V c, V d, V e, V f, V g, V h, V i, V j, V k, V l, V m) NO(DeleteService, 5, V a)
NO(QueryServiceConfigW, 5, V a, V b, V c, V d) NO(QueryServiceObjectSecurity, 5, V a, V b, V c, V d, V e) NO(QueryServiceStatusEx, 5, V a, V b, V c, V d, V e) NO(SetServiceObjectSecurity, 5, V a, V b, V c) NO(StartServiceW, 5, V a, V b, V c) NO(RegisterServiceCtrlHandlerW, 1063, V a, V b) NO(SetServiceStatus, 6, V a, V b)
// Crittografia di sistema
NO(CryptVerifySignatureA, 0x80090006, V a, V b, V c, V d, V e, V f) NO(CertGetEnhancedKeyUsage, 0x80092004, V a, V b, V c, V d) NO(CryptEncodeObject, 0x80092004, V a, V b, V c, V d, V e) NO(CryptImportPublicKeyInfo, 0x80092004, V a, V b, V c, V d) NO(CryptVerifyCertificateSignatureEx, 0x80092004, V a, V b, V c, V d, V e, V f, V g, V h)
DICE(BCryptDeriveKey, 0xC00000BB, V a, V b, V c, V d, V e, V f, V g) DICE(BCryptDestroySecret, 0xC00000BB, V a) DICE(BCryptKeyDerivation, 0xC00000BB, V a, V b, V c, V d, V e, V f) DICE(BCryptSecretAgreement, 0xC00000BB, V a, V b, V c, V d)
// Copia istantanea di un processo, condivisioni di rete
DICE(PssCaptureSnapshot, 50, V a, V b, V c, V d) DICE(PssFreeSnapshot, 50, V a, V b) DICE(PssQuerySnapshot, 50, V a, V b, V c, V d)
DICE(WNetOpenEnumA, 1222, V a, V b, V c, V d, V e) DICE(WNetEnumResourceA, 1222, V a, V b, V c, V d) DICE(WNetGetUniversalNameA, 2250, V a, V b, V c, V d)
// Oggetti da mettere dentro i documenti di altri programmi (OLE)
DICE(CreateOleAdviseHolder, 0x80004001, V a) DICE(OleCreateDefaultHandler, 0x80004001, V a, V b, V c, V d) DICE(OleRegGetMiscStatus, 0x80040154, V a, V b, V c) DICE(OleRegGetUserType, 0x80040154, V a, V b, V c) DICE(DispInvoke, 0x80004001, V a, V b, V c, V d, V e, V f, V g, V h) DICE(OleSaveToStream, 0x80004001, V a, V b) DICE(WriteClassStm, 0x80004001, V a, V b)
DICE(PSCoerceToCanonicalValue, 0x80004001, V a, V b) DICE(PSCreateMemoryPropertyStore, 0x80004001, V a, V b) DICE(RegisterBindStatusCallback, 0x80004001, V a, V b, V c, V d) DICE(ADsGetObject, 0x80004001, V a, V b, V c)
// Media Foundation: senza, i filmati nei documenti si aprono con il lettore di Universal OS
DICE(MFStartup, 0x80004001, V a, V b) DICE(MFShutdown, 0, void) DICE(MFCreateMediaType, 0x80004001, V a) DICE(MFCreateAttributes, 0x80004001, V a, V b) DICE(MFPCreateMediaPlayer, 0x80004001, V a, V b, V c, V d, V e, V f) DICE(MFCreateSourceReaderFromURL, 0x80004001, V a, V b, V c)
// Server web del sistema (http.sys)
DICE(HttpInitialize, 50, V a, V b, V c) DICE(HttpTerminate, 0, V a, V b) DICE(HttpCreateServerSession, 50, V a, V b, V c) DICE(HttpCreateRequestQueue, 50, V a, V b, V c, V d, V e) DICE(HttpShutdownRequestQueue, 50, V a) DICE(HttpAddUrlToUrlGroup, 50, V a, V b, V c, V d, V e, V f) DICE(HttpRemoveUrlFromUrlGroup, 50, V a, V b, V c, V d)
#ifdef _WIN64 // identificativi da 8 byte: a 32 bit occuperebbero due posti
DICE(HttpCreateUrlGroup, 50, V a, V b, V c) DICE(HttpSetUrlGroupProperty, 50, V a, V b, V c, V d) DICE(HttpReceiveHttpRequest, 50, V a, V b, V c, V d, V e, V f, V g) DICE(HttpSendHttpResponse, 50, V a, V b, V c, V d, V e, V f, V g, V h, V i, V j)
#else
DICE(HttpCreateUrlGroup, 50, unsigned long long a, V b, V c) DICE(HttpSetUrlGroupProperty, 50, unsigned long long a, V b, V c, V d) DICE(HttpReceiveHttpRequest, 50, V a, unsigned long long b, V c, V d, V e, V f, V g) DICE(HttpSendHttpResponse, 50, V a, unsigned long long b, V c, V d, V e, V f, V g, V h, V i, V j)
#endif
__INTPTR_TYPE__ ldap_vuota(void) { return 0; } // elenchi aziendali (LDAP): "nessun collegamento"
