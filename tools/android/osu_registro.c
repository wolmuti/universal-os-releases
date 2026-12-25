#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/stat.h>
#include <unistd.h>
#include <stdint.h>
int main(void){int s=socket(AF_UNIX,SOCK_DGRAM,0);struct sockaddr_un a={AF_UNIX,"/dev/socket/logdw"};mkdir("/dev/socket",0755);unlink(a.sun_path);
if(bind(s,(void*)&a,sizeof a)){perror("bind");return 1;}chmod(a.sun_path,0666);
if(fork())return 0; static char b[8192],o[12000];for(;;){int n=recv(s,b,sizeof b-1,0);if(n<13)continue;b[n]=0;if((unsigned char)b[0]==2||(unsigned char)b[0]==6)continue;
int tid=*(uint16_t*)(b+1);int p=(unsigned char)b[11];char*t=b+12;char*m=t+strlen(t)+1;if(m>b+n)m="";int k=snprintf(o,sizeof o,"L %c %d %s: %.3000s\n","??VDIWEFS"[p<9?p:0],tid,t,m);write(1,o,k);}}
