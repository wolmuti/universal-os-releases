#!/usr/bin/env python3
# Scrive src/riserva.h: l'elenco delle funzioni di Windows che non realizziamo, con i byte di argomenti da togliere
# dalla pila a 32 bit e il tipo di risposta "non disponibile". load.c le usa per aprire lo stesso i programmi che
# le nominano: se poi le chiamano ricevono un errore, come in un Windows senza quel servizio.
# Uso: riserva.py (dopo make, che produce out/osu64.dll). Nomi e misure arrivano dalle librerie d'importazione di mingw-w64.
import re,subprocess,os,pefile
D=os.path.dirname(os.path.abspath(__file__))+'/../'
def run(*a):return subprocess.run(a,capture_output=True,text=True).stdout
src=open(D+'src/load.c').read();nostre=re.search(r'builtin = "([^"]*)"',src)[1].split()
altre='''authz cabinet d3d8 d3d10 d3d10_1 d3d11 d3d12 dxgi dxva2 dcomp dnsapi dhcpcsvc dbgeng ddraw dsound dinput dinput8 evr fwpuclnt icmp
inetcomm ktmw32 loadperf mscms msctfmonitor msdmo mspatcha msports ncrypt ndfapi netutils ntdsapi olepro32 pdh qwave rasapi32 rstrtmgr samcli scarddlg
schannel sfc sfc_os snmpapi srvcli tapi32 tdh traffic uiautomationcore virtdisk vdmdbg wevtapi wincodec winscard winusb wkscli wlanapi wsdapi wsnmp32
wtsapi32 xinput1_3 xinput1_4 xinput9_1_0 xmllite xolehlp xpsprint msimg32 t2embed uxtheme query resutils clusapi credui cryptui cryptdll cryptnet cryptxml
davclnt dssec dsuiext eappcfg esent faultrep gpedit hlink htmlhelp imgutil iprop irprops.cpl kernel32 lpk mf mfcore mfsrcsnk msdrm msrating mssign32 mstask netjoin
ntlanman ntmarta p2p pstorec regapi rpcns4 rtutils slc sspicli sxs tbs twinapi urlmon usp10 vssapi wer winbio windows.ui winsta wofutil wscapi webservices
d3dcompiler_47 bluetoothapis avrt apphelp clbcatq dwrite mmdevapi msctf inputhost coremessaging profapi umpdc wldp edputil runtimeobject icu icuuc icuin'''.split()
p=pefile.PE(D+'out/osu64.dll',fast_load=True);p.parse_data_directories([0])
nostro={s.name.decode() for s in p.DIRECTORY_ENTRY_EXPORT.symbols if s.name}
L='/usr/i686-w64-mingw32/lib/';arg={};dll=set()
for d in dict.fromkeys(nostre+altre):
    f=L+'lib'+d.replace('.drv','')+'.a'
    if d.startswith(('msvc','ucrt','crtdll','vcruntime')):continue
    dll.add(d)
    if not os.path.exists(f):continue
    for m in re.finditer(r' T _(\w+?)(?:@(\d+))?$',run('i686-w64-mingw32-nm',f),re.M):arg.setdefault(m[1],int(m[2]or 0))
h='''windows.h winternl.h ntstatus.h winsock2.h ws2tcpip.h iphlpapi.h wininet.h winhttp.h shlobj.h shlwapi.h shobjidl.h setupapi.h cfgmgr32.h wincrypt.h bcrypt.h ncrypt.h
wintrust.h tlhelp32.h psapi.h dbghelp.h aclapi.h sddl.h lm.h msi.h msiquery.h uxtheme.h dwmapi.h ole2.h oleauto.h propvarutil.h powrprof.h userenv.h winspool.h mmsystem.h windns.h
dxgi.h d3d11.h d3d9.h wtsapi32.h usp10.h imm.h rpc.h pdh.h winevt.h sensapi.h security.h icm.h mlang.h mfapi.h roapi.h winstring.h restartmanager.h ntsecapi.h winscard.h wlanapi.h xmllite.h'''.split()
pre='#define SECURITY_WIN32\n#define _WIN32_WINNT 0x0A00\n#define INITGUID\n';ok=[]
def E(hs):return subprocess.run(['i686-w64-mingw32-gcc','-E','-P','-x','c','-'],input=pre+''.join('#include <%s>\n'%x for x in ['winsock2.h']+hs),capture_output=True,text=True)
t='\n'.join(E([x]).stdout for x in h if x!='ntstatus.h');t=re.sub(r'\s+',' ',t);tipo={}
for m in re.finditer(r'([A-Za-z_]\w*) (?:__attribute__ ?\(\([^()]*(?:\([^()]*\))?[^()]*\)\) ?)+(\w+) ?\(',t):tipo.setdefault(m[2],m[1])
# risposte: 0 = zero con errore, 1 = HRESULT, 2 = codice d'errore di Windows, 3 = NTSTATUS, 4 = -1
def ris(n):
    r=tipo.get(n,'')
    if r in('HRESULT','SECURITY_STATUS','THEMEAPI'):return 1
    if r in('LONG','LSTATUS','NET_API_STATUS','DNS_STATUS','RPC_STATUS','CONFIGRET','PDH_STATUS','UINT') and re.match('Reg|Net|Dns|Rpc|Uuid|CM_|Pdh|Msi|Rm',n):return 2
    if n.startswith(('Msi','Net','Dns','RegS','RegG','RegL','RegQ','Rm','Get.*Table')):return 2
    if r=='DWORD' and re.match(r'Rm|Set(Named)?Security|Get(Named|Security|Effective)|SetEntries|BuildSec|Wlan|Evt|Convert|Get.*(Table|Row)|Create.*Entry|Notify|Net|Dns|Power',n):return 2
    if r=='NTSTATUS' or r=='NTAPI' or re.match('Nt|Zw|BCrypt|Lsa|Rtl(Create|Query|Set|Get|Add|Init)',n):return 3
    if n.startswith(('NCrypt','Ro','Windows','SH','Co','Ole','DXGI','D3D','Dwm','MF','Prop','Script','Url','Uia','CreateDXGI')) and r in('','STDAPI'):return 1
    if n.startswith('WSA') and r in('int','INT',''):return 4
    return 0
v=[]
for n in sorted(arg):
    if n in nostro or 'k_'+n in nostro or n.startswith(('_','DllMain','DllReg','DllUnreg','DllInst','DllGet','DllCan')) or len(n)>90:continue
    v.append('%s%c%c'%(n,48+min(arg[n]//4,70),48+ris(n)))
o=['// Scritto da strumenti/riserva.py: non modificare a mano. Nome, parole di argomenti (\'0\' + n), tipo di risposta.']
o.append('static const char riserva_dll[] = " %s ";'%' '.join(sorted(dll-set(nostre))))
o.append('static const char riserva_fun[] =');r='';
for x in v:
    if len(r)+len(x)>170:o.append('    "%s"'%r);r=''
    r+=x+'\\0'
o.append('    "%s";'%r);open(D+'src/riserva.h','w').write('\n'.join(o)+'\n');print(len(v),'funzioni',len(dll),'librerie')
