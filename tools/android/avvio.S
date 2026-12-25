.globl _start
_start: xor %ebp,%ebp
 mov %rsp,%rdi
 and $-16,%rsp
 xor %esi,%esi
 lea main(%rip),%rdx
 lea vuoti(%rip),%rcx
 call __libc_init@PLT
 hlt
.data
vuoti: .quad nulla, nulla, nulla, 0
nulla: .quad -1, 0
