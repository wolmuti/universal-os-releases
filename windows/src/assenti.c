// ---------------- quello che qui non esiste: chi lo chiede riceve l'errore di un Windows senza quel servizio ----------------
// Senza le intestazioni di Windows: contano solo il nome e quanti argomenti togliere dalla pila.
void __stdcall SetLastError(unsigned long);
#define A_ void *
#define X0 (void)
#define X1 (A_ a)
#define X2 (A_ a, A_ b)
#define X3 (A_ a, A_ b, A_ c)
#define X4 (A_ a, A_ b, A_ c, A_ d)
#define X5 (A_ a, A_ b, A_ c, A_ d, A_ e)
#define X6 (A_ a, A_ b, A_ c, A_ d, A_ e, A_ f)
#define X7 (A_ a, A_ b, A_ c, A_ d, A_ e, A_ f, A_ g)
#define X8 (A_ a, A_ b, A_ c, A_ d, A_ e, A_ f, A_ g, A_ h)
#define X9 (A_ a, A_ b, A_ c, A_ d, A_ e, A_ f, A_ g, A_ h, A_ i)
#define X10 (A_ a, A_ b, A_ c, A_ d, A_ e, A_ f, A_ g, A_ h, A_ i, A_ j)
#define N(F, K, E) __INTPTR_TYPE__ __stdcall F X##K { SetLastError(E); return 0; }
#define H(F, K, V) __INTPTR_TYPE__ __stdcall F X##K { return (__INTPTR_TYPE__)(int)(V); }
// bcrypt
H(BCryptDecrypt, 10, 0xC00000BB) H(BCryptDestroyKey, 1, 0xC00000BB) H(BCryptEncrypt, 10, 0xC00000BB) H(BCryptExportKey, 7, 0xC00000BB) H(BCryptFinalizeKeyPair, 2, 0xC00000BB) H(BCryptGenerateKeyPair, 4, 0xC00000BB) H(BCryptGenerateSymmetricKey, 7, 0xC00000BB) H(BCryptImportKey, 9, 0xC00000BB) H(BCryptImportKeyPair, 7, 0xC00000BB) H(BCryptVerifySignature, 7, 0xC00000BB) 
// crypt32
N(CertAddCRLContextToStore, 4, 0x80092004) N(CertAddCertificateContextToStore, 4, 0x80092004) N(CertAddStoreToCollection, 4, 0x80092004) N(CertCompareCertificate, 3, 0x80092004) N(CertCompareCertificateName, 3, 0x80092004) N(CertCreateCRLContext, 3, 0x80092004) N(CertDuplicateCertificateContext, 1, 0x80092004) N(CertDuplicateStore, 1, 0x80092004) N(CertEnumCRLsInStore, 2, 0x80092004) N(CertFindCertificateInCRL, 5, 0x80092004) N(CertFindExtension, 3, 0x80092004) N(CertFreeCRLContext, 1, 0x80092004) N(CertGetNameStringA, 6, 0x80092004) N(CertGetPublicKeyLength, 2, 0x80092004) N(CertGetSubjectCertificateFromStore, 3, 0x80092004) N(CertStrToNameW, 7, 0x80092004) N(CertVerifySubjectCertificateContext, 3, 0x80092004) 
// user32
N(CloseGestureInfoHandle, 1, 50) 
// ole32
H(CreateDataAdviseHolder, 1, 0x80004001) 
// user32
N(CreateDesktopW, 6, 50) 
// gdi32
N(CreateScalableFontResourceW, 4, 50) 
// crypt32
N(CryptAcquireCertificatePrivateKey, 6, 0x80092004) N(CryptDecodeObject, 7, 0x80092004) N(CryptDecodeObjectEx, 8, 0x80092004) N(CryptEncodeObjectEx, 7, 0x80092004) N(CryptExportPublicKeyInfoFromBCryptKeyHandle, 7, 0x80092004) N(CryptImportPublicKeyInfoEx2, 5, 0x80092004) N(CryptMsgControl, 4, 0x80092004) N(CryptMsgOpenToDecode, 6, 0x80092004) N(CryptMsgOpenToEncode, 6, 0x80092004) N(CryptMsgUpdate, 4, 0x80092004) N(CryptRetrieveTimeStamp, 10, 0x80092004) N(CryptVerifyTimeStampSignature, 8, 0x80092004) 
// gdi32
N(DeleteMetaFile, 1, 50) 
// winspool.drv
N(DeviceCapabilitiesW, 5, 50) 
// gdi32
N(GetEnhMetaFileW, 1, 50) 
// user32
N(GetGestureInfo, 2, 50) 
// kernel32
 
// winspool.drv
N(GetPrinterW, 5, 50) 
// imm32
N(ImmGetProperty, 2, 50) 
// userenv
N(LoadUserProfileW, 2, 50) 
// advapi32
N(LogonUserW, 6, 50) 
// ncrypt
H(NCryptDecrypt, 8, 0x80090029) H(NCryptDeriveKey, 7, 0x80090029) H(NCryptFreeObject, 1, 0x80090029) H(NCryptGetProperty, 6, 0x80090029) H(NCryptImportKey, 8, 0x80090029) H(NCryptSecretAgreement, 4, 0x80090029) H(NCryptSignHash, 8, 0x80090029) 
// ole32
H(OleCreate, 7, 0x80004001) H(OleCreateFromData, 7, 0x80004001) H(OleCreateFromFile, 8, 0x80004001) H(OleCreateLinkToFile, 7, 0x80004001) N(OleIsRunning, 1, 0) H(OleLoad, 4, 0x80004001) H(OleQueryCreateFromData, 1, 1) H(OleSave, 3, 0x80004001) H(OleSetContainedObject, 2, 0x80004001) 
// oledlg
N(OleUIInsertObjectW, 1, 50) 
// crypt32
N(PFXImportCertStore, 3, 0x80092004) N(PFXIsPFXBlob, 1, 0x80092004) N(PFXVerifyPassword, 3, 0x80092004) 
// shell32
H(SHGetPropertyStoreForWindow, 3, 0x80004001) 
// usp10
H(ScriptFreeCache, 1, 0) H(ScriptItemize, 7, 0x80004001) H(ScriptShape, 10, 0x80004001) 
// gdi32
N(SetMetaFileBitsEx, 2, 50) 
// setupapi
N(SetupDiDestroyDeviceInfoList, 1, 50) N(SetupDiEnumDeviceInfo, 3, 259) __INTPTR_TYPE__ __stdcall SetupDiGetClassDevsW X4 { SetLastError(259); return -1; } N(SetupDiGetDeviceRegistryPropertyW, 7, 50) 
// ole32
H(StgCreateDocfile, 4, 0x80004001) H(StgOpenStorage, 6, 0x80004001) 
// dbghelp
 N(SymRefreshModuleList, 1, 50) 
// kernel32
 
// userenv
N(UnloadUserProfile, 2, 50) 
// mpr
H(WNetCancelConnection2W, 3, 2250) 
// wer
H(WerAddExcludedApplication, 2, 0) 
// winhttp
N(WinHttpCloseHandle, 1, 50) N(WinHttpGetProxyForUrl, 4, 50) N(WinHttpOpen, 5, 50) 
// ole32
H(WriteClassStg, 2, 0x80004001) H(WriteFmtUserTypeStg, 3, 0x80004001) 
H(DavGetHTTPFromUNCPath, 3, 53)
H(CryptDeriveKey, 5, 0) H(CryptDestroyKey, 1, 0) H(CryptEncrypt, 7, 0) H(CryptDecrypt, 6, 0)
// rete, chieste dal modulo socket di Python
H(ConvertInterfaceLuidToNameW, 3, 50) H(GetIfTable2Ex, 2, 50) H(FreeMibTable, 1, 0) N(if_nametoindex, 1, 50) N(if_indextoname, 2, 50)
__INTPTR_TYPE__ __stdcall WSADuplicateSocketW X3 { SetLastError(10045); return -1; }
// presentazioni a distanza: il servizio Bluetooth non c'e'
N(EnumServicesStatusA, 8, 50) __INTPTR_TYPE__ __stdcall WSASetServiceW X3 { SetLastError(10050); return -1; }
