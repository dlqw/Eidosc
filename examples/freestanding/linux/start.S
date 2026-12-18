// The kernel supplies the initial stack. A positive PID means success.
.text
.globl _start
_start:
#ifdef __aarch64__
    bl ed_probe
    cmp w0, #0
    cset w0, le
    mov x8, #93
    svc #0
#elif defined(__x86_64__)
    call ed_probe
    test %eax, %eax
    setle %dil
    movzbl %dil, %edi
    mov $60, %eax
    syscall
#else
#error Unsupported architecture
#endif
.section .note.GNU-stack,"",%progbits
