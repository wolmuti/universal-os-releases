// Aritmetica a 64 bit per i programmi a 32 bit: i compilatori di Microsoft la chiamano per nome
// (da ntdll.dll o dalla libreria C) invece di scriverla sul posto. Gli scorrimenti ricevono il numero
// in EDX:EAX e i passi in CL; divisioni e prodotti ricevono i due numeri sulla pila e la ripuliscono.
#ifdef __i386__
long long __stdcall _allmul(long long a, long long b) { return a * b; }
long long __stdcall _alldiv(long long a, long long b) { return b ? a / b : 0; }
long long __stdcall _allrem(long long a, long long b) { return b ? a % b : 0; }
unsigned long long __stdcall _aulldiv(unsigned long long a, unsigned long long b) { return b ? a / b : 0; }
unsigned long long __stdcall _aullrem(unsigned long long a, unsigned long long b) { return b ? a % b : 0; }
asm(".globl __allshl\n__allshl:\n cmp $64,%cl\n jae 2f\n cmp $32,%cl\n jae 1f\n shld %cl,%eax,%edx\n shl %cl,%eax\n ret\n"
    "1: mov %eax,%edx\n xor %eax,%eax\n and $31,%cl\n shl %cl,%edx\n ret\n2: xor %eax,%eax\n xor %edx,%edx\n ret\n");
asm(".globl __aullshr\n__aullshr:\n cmp $64,%cl\n jae 2f\n cmp $32,%cl\n jae 1f\n shrd %cl,%edx,%eax\n shr %cl,%edx\n ret\n"
    "1: mov %edx,%eax\n xor %edx,%edx\n and $31,%cl\n shr %cl,%eax\n ret\n2: xor %eax,%eax\n xor %edx,%edx\n ret\n");
asm(".globl __allshr\n__allshr:\n cmp $64,%cl\n jae 2f\n cmp $32,%cl\n jae 1f\n shrd %cl,%edx,%eax\n sar %cl,%edx\n ret\n"
    "1: mov %edx,%eax\n sar $31,%edx\n and $31,%cl\n sar %cl,%eax\n ret\n2: sar $31,%edx\n mov %edx,%eax\n ret\n");
// Quoziente in EDX:EAX e resto in EBX:ECX.
asm(".globl __alldvrm\n__alldvrm:\n pushl 16(%esp)\n pushl 16(%esp)\n pushl 16(%esp)\n pushl 16(%esp)\n call __allrem@16\n push %edx\n push %eax\n"
    " pushl 24(%esp)\n pushl 24(%esp)\n pushl 24(%esp)\n pushl 24(%esp)\n call __alldiv@16\n pop %ecx\n pop %ebx\n ret $16\n");
asm(".globl __aulldvrm\n__aulldvrm:\n pushl 16(%esp)\n pushl 16(%esp)\n pushl 16(%esp)\n pushl 16(%esp)\n call __aullrem@16\n push %edx\n push %eax\n"
    " pushl 24(%esp)\n pushl 24(%esp)\n pushl 24(%esp)\n pushl 24(%esp)\n call __aulldiv@16\n pop %ecx\n pop %ebx\n ret $16\n");
#endif
