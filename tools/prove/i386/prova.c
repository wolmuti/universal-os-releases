// Prova dei programmi Linux a 32 bit (kernel/src/compat.rs): gcc -m32 -O1 -static -pthread prova.c -o prova, poi "linux ./prova" nel Terminale.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/time.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <time.h>
#include <ucontext.h>
#include <unistd.h>
static int male; __thread int mio=7;
#define V(n,c) do{int ok=(c);printf("%s %s",ok?"ok  ":"MALE",n);if(!ok){male++;printf(" (errno %d)",errno);}puts("");fflush(stdout);}while(0)
static volatile int segn,info_ok; static double fz;
static void h1(int s){segn=s; volatile double d=1.5; d*=2;}
static void h2(int s,siginfo_t*i,void*u){ucontext_t*c=u;segn=s;info_ok=i->si_pid==getpid()&&c->uc_mcontext.gregs[REG_EIP]!=0;}
static void h3(int s,siginfo_t*i,void*u){ucontext_t*c=u;info_ok=(long)i->si_addr==0x10;c->uc_mcontext.gregs[REG_EIP]+=2;segn=s;}
static pthread_mutex_t m=PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t cv=PTHREAD_COND_INITIALIZER; static int conta;
static void*th(void*a){mio=(int)(long)a;for(int i=0;i<2000;i++){pthread_mutex_lock(&m);conta++;pthread_mutex_unlock(&m);}usleep(1000);void*r=(void*)(long)(mio==(int)(long)a);pthread_mutex_lock(&m);pthread_cond_broadcast(&cv);pthread_mutex_unlock(&m);return r;}
static volatile int arrivato;
static void*aspetta(void*q){int n=0;sigwait(q,&n);arrivato=n;return 0;}
int main(int c,char**v){
 if(c>1){printf("figlio %s %s\n",v[1],getenv("PROVA")?:"-");return 5;}
 V("misura",sizeof(void*)==4);
 pthread_t t[6];int tl=1;for(long i=0;i<6;i++)pthread_create(t+i,0,th,(void*)(i+100));for(int i=0;i<6;i++){void*r;pthread_join(t[i],&r);tl&=!!r;}
 V("thread",conta==12000);V("dati per thread",tl&&mio==7);
 signal(SIGUSR1,h1);double x=3.25;raise(SIGUSR1);V("segnale",segn==SIGUSR1&&x==3.25);
 struct sigaction a={0};a.sa_sigaction=h2;a.sa_flags=SA_SIGINFO;sigaction(SIGUSR2,&a,0);kill(getpid(),SIGUSR2);V("segnale con dati",segn==SIGUSR2&&info_ok);
 stack_t ss={.ss_sp=malloc(65536),.ss_size=65536};sigaltstack(&ss,0);a.sa_sigaction=h3;a.sa_flags=SA_SIGINFO|SA_ONSTACK;sigaction(SIGSEGV,&a,0);info_ok=0;
 __asm__ volatile("mov $0x10,%%eax; mov (%%eax),%%eax":::"eax");V("errore di memoria",segn==SIGSEGV&&info_ok);
 int p[2];pipe(p);struct pollfd pf={p[0],POLLIN};V("poll scade",poll(&pf,1,50)==0);write(p[1],"ab",2);V("poll",poll(&pf,1,1000)==1);
 fd_set fs;FD_ZERO(&fs);FD_SET(p[0],&fs);struct timeval tv={1,0};V("select",select(p[0]+1,&fs,0,0,&tv)==1);
 int e=epoll_create1(0);struct epoll_event ev={EPOLLIN,{.u64=0x123456789ULL}},o;epoll_ctl(e,EPOLL_CTL_ADD,p[0],&ev);V("epoll",epoll_wait(e,&o,1,1000)==1&&o.data.u64==0x123456789ULL);
 int s[2];socketpair(AF_UNIX,SOCK_STREAM,0,s);char b[64],cm[CMSG_SPACE(4)];struct iovec io={"ciao",4};struct msghdr mh={.msg_iov=&io,.msg_iovlen=1,.msg_control=cm,.msg_controllen=sizeof cm};
 struct cmsghdr*k=CMSG_FIRSTHDR(&mh);k->cmsg_level=SOL_SOCKET;k->cmsg_type=SCM_RIGHTS;k->cmsg_len=CMSG_LEN(4);memcpy(CMSG_DATA(k),&p[0],4);V("sendmsg",sendmsg(s[0],&mh,0)==4);
 memset(cm,0,sizeof cm);struct iovec i2={b,64};struct msghdr m2={.msg_iov=&i2,.msg_iovlen=1,.msg_control=cm,.msg_controllen=sizeof cm};int n=recvmsg(s[1],&m2,0);k=CMSG_FIRSTHDR(&m2);int nf=-1;if(k)memcpy(&nf,CMSG_DATA(k),4);char q[4]={0};V("recvmsg con file",n==4&&nf>0&&read(nf,q,2)==2&&!strcmp(q,"ab"));
 tv.tv_sec=0;tv.tv_usec=50000;setsockopt(s[0],SOL_SOCKET,SO_RCVTIMEO,&tv,sizeof tv);V("recv scade",recv(s[0],b,1,0)==-1&&errno==EAGAIN);
 struct stat st;V("stat",!stat("/etc/passwd",&st)&&S_ISREG(st.st_mode)&&st.st_size>10&&st.st_mtime>0);struct statfs sf;V("statfs",!statfs("/",&sf)&&sf.f_blocks>0&&sf.f_bsize==4096);
 FILE*f=fopen("/tmp/t32","w+");fprintf(f,"%s","0123456789");fflush(f);V("lseek/pread",lseek(fileno(f),-3,SEEK_END)==7&&pread(fileno(f),b,2,4)==2&&b[0]=='4');
 char*mm=mmap(0,4096,PROT_READ|PROT_WRITE,MAP_SHARED,fileno(f),0);V("mmap",mm!=MAP_FAILED&&mm[3]=='3');struct flock fl={F_WRLCK,SEEK_SET,0,10};V("blocco del file",!fcntl(fileno(f),F_SETLK,&fl));
 struct timespec ta,tb;clock_gettime(CLOCK_MONOTONIC,&ta);usleep(30000);clock_gettime(CLOCK_MONOTONIC,&tb);long d=(tb.tv_sec-ta.tv_sec)*1000+(tb.tv_nsec-ta.tv_nsec)/1000000;V("orologio",d>=29&&d<2000&&time(0)>1700000000);
 pthread_mutex_lock(&m);clock_gettime(CLOCK_REALTIME,&ta);ta.tv_nsec+=50000000;if(ta.tv_nsec>=1000000000)ta.tv_nsec-=1000000000,ta.tv_sec++;V("attesa con scadenza",pthread_cond_timedwait(&cv,&m,&ta)==ETIMEDOUT);pthread_mutex_unlock(&m);
 struct itimerval it={{0,0},{0,20000}};signal(SIGALRM,h1);setitimer(ITIMER_REAL,&it,0);segn=0;pause();V("sveglia",segn==SIGALRM);
 fflush(stdout);setenv("PROVA","si",1);pid_t g=fork();if(!g){execl("/proc/self/exe","t","a",NULL);_exit(9);}int w;waitpid(g,&w,0);V("fork ed exec",WIFEXITED(w)&&WEXITSTATUS(w)==5);
 FILE*pp=popen("echo da bash","r");V("popen a 64 bit",fgets(b,64,pp)&&!strcmp(b,"da bash\n"));pclose(pp);
 void*gr=malloc(300<<20);V("300 MB",gr&&memset(gr,1,1<<20));
 {sigset_t q;sigemptyset(&q);sigaddset(&q,SIGQUIT);signal(SIGQUIT,SIG_IGN);pthread_sigmask(SIG_BLOCK,&q,0);pthread_t t;pthread_create(&t,0,aspetta,&q);usleep(200000);pthread_kill(t,SIGQUIT);usleep(300000);V("sigwait di un segnale ignorato",arrivato==SIGQUIT);}
 printf("prove fallite: %d\n",male);return male;}
