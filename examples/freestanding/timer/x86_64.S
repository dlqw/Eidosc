// Multiboot 1 address header. QEMU loads the flat image in protected mode.
.section .text.start,"ax"
.code32
.balign 4
header:
    .long 0x1badb002, 0x10000, -(0x1badb002 + 0x10000)
    .long header, header, __load_end, __end, _start
.global _start
_start:
    cli
    cld
    lgdt gdt_ptr
    mov %cr4, %eax
    or $0x620, %eax                 // PAE, OSFXSR, OSXMMEXCPT
    mov %eax, %cr4
    mov $pml4, %eax
    mov %eax, %cr3
    mov $0xc0000080, %ecx
    rdmsr
    or $0x100, %eax
    wrmsr
    mov %cr0, %eax
    and $~12, %eax
    or $0x80000003, %eax
    mov %eax, %cr0
    ljmp $8, $long_mode
.code64
long_mode:
    mov $16, %ax
    mov %ax, %ss
    mov %ax, %ds
    mov %ax, %es
    mov $__stack_a, %rsp
    mov $__zero_start, %edi
    mov $__zero_end, %ecx
    sub %edi, %ecx
    xor %eax, %eax
    rep stosb
    movq $0x1234, __guard_a
    movq $0x5678, __guard_b
    mov $irq0, %eax
    mov %ax, idt+512
    movl $0x8e000008, idt+514
    shr $16, %eax
    mov %ax, idt+518
    lidt idtr
    // Remap both 8259s, leaving only the PIT unmasked.
    mov $0x11, %al
    out %al, $0x20
    out %al, $0xa0
    mov $32, %al
    out %al, $0x21
    mov $40, %al
    out %al, $0xa1
    mov $4, %al
    out %al, $0x21
    mov $2, %al
    out %al, $0xa1
    mov $1, %al
    out %al, $0x21
    out %al, $0xa1
    mov $255, %al
    out %al, $0xa1
    mov $254, %al
    out %al, $0x21
    jmp task_a

// The interrupt frame has five words. Saving fifteen GPRs restores
// 16-byte alignment for FXSAVE and the SysV call into Eidos.
irq0:
    push %rax
    push %rbx
    push %rcx
    push %rdx
    push %rsi
    push %rdi
    push %rbp
    push %r8
    push %r9
    push %r10
    push %r11
    push %r12
    push %r13
    push %r14
    push %r15
    sub $512, %rsp
    fxsave64 (%rsp)
    cld
    mov $0x20, %al
    out %al, $0x20
    mov %rsp, %rdi
    call ed_switchFrame
    test %rax, %rax
    jz task_b
    cmp $__stack_a-672, %rax
    je restore
    cmp $__stack_b-672, %rax
    jne fail
restore:
    mov %rax, %rsp
    fxrstor64 (%rsp)
    add $512, %rsp
    pop %r15
    pop %r14
    pop %r13
    pop %r12
    pop %r11
    pop %r10
    pop %r9
    pop %r8
    pop %rbp
    pop %rdi
    pop %rsi
    pop %rdx
    pop %rcx
    pop %rbx
    pop %rax
    iretq

.macro wait_tick base, top
    mov $0x30, %al                 // channel 0, mode 0, one shot
    out %al, $0x43
    mov $0x00, %al
    out %al, $0x40
    mov $0x40, %al
    out %al, $0x40
    mov $\base, %eax
    movq %rax, %xmm0
    movq %rax, %xmm15
    mov $\base+1, %rax
    mov $\base+2, %rbx
    mov $\base+3, %rcx
    mov $\base+4, %rdx
    mov $\base+5, %rsi
    mov $\base+6, %rdi
    mov $\base+7, %rbp
    mov $\base+8, %r8
    mov $\base+9, %r9
    mov $\base+10, %r10
    mov $\base+11, %r11
    mov $\base+12, %r12
    mov $\base+13, %r13
    mov $\base+14, %r14
    mov $\base+15, %r15
    stc
    sti
    hlt
    cli
    jnc fail
    cmp $\top, %rsp
    jne fail
    cmp $\base+1, %rax
    jne fail
    cmp $\base+2, %rbx
    jne fail
    cmp $\base+3, %rcx
    jne fail
    cmp $\base+4, %rdx
    jne fail
    cmp $\base+5, %rsi
    jne fail
    cmp $\base+6, %rdi
    jne fail
    cmp $\base+7, %rbp
    jne fail
    cmp $\base+8, %r8
    jne fail
    cmp $\base+9, %r9
    jne fail
    cmp $\base+10, %r10
    jne fail
    cmp $\base+11, %r11
    jne fail
    cmp $\base+12, %r12
    jne fail
    cmp $\base+13, %r13
    jne fail
    cmp $\base+14, %r14
    jne fail
    cmp $\base+15, %r15
    jne fail
    movq %xmm0, %rax
    cmp $\base, %rax
    jne fail
    movq %xmm15, %rax
    cmp $\base, %rax
    jne fail
.endm

task_a:
    wait_tick 100, __stack_a
    movb $1, resumed
    wait_tick 300, __stack_a
    jmp fail
task_b:
    mov $__stack_b, %rsp
    wait_tick 200, __stack_b
    cmpb $1, resumed
    jne fail
    cmpq $0x1234, __guard_a
    jne fail
    cmpq $0x5678, __guard_b
    jne fail
    mov $79, %al
    out %al, $0xe9
    mov $75, %al
    out %al, $0xe9
    mov $10, %al
    out %al, $0xe9
halt:
    hlt
    jmp halt
fail:
    mov $33, %al
    out %al, $0xe9
    jmp halt

.section .data
.balign 8
gdt:
    .quad 0, 0x00af9a000000ffff, 0x00cf92000000ffff
gdt_ptr:
    .word 23
    .long gdt
idtr:
    .word 4095
    .quad idt
.balign 4096
pml4:
    .quad pdpt + 3
    .zero 4088
pdpt:
    .quad pd + 3
    .zero 4088
pd:
    .quad 0x83                    // identity map first 2 MiB
    .zero 4088
.section .bss
.balign 16
idt: .zero 4096
resumed: .zero 1
