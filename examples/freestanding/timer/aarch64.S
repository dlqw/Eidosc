// QEMU virt GICv2, non-secure EL1h, physical timer PPI 30.
.section .text.start,"ax"
.global _start
_start:
    msr daifset, #0xf
    msr spsel, #1
    ldr x0, =__stack_a
    mov sp, x0
    ldr x0, =__zero_start
    ldr x1, =__zero_end
1:  cmp x0, x1
    b.hs 2f
    stp xzr, xzr, [x0], #16
    b 1b
2:  ldr x0, =__guard_a
    mov x1, #0x1234
    str x1, [x0]
    ldr x0, =__guard_b
    mov x1, #0x5678
    str x1, [x0]
    mov x0, #(3 << 20)
    msr cpacr_el1, x0
    adr x0, vectors
    msr vbar_el1, x0
    isb
    mov x0, #0x08000000
    mov w1, #1
    str w1, [x0]
    mov w1, #0x40
    strb w1, [x0, #0x41e]
    mov w1, #(1 << 30)
    str w1, [x0, #0x100]
    ldr x0, =0x08010000
    mov w1, #255
    str w1, [x0, #4]
    mov w1, #1
    str w1, [x0]
    dsb sy
    isb
    b task_a
    .ltorg

.balign 2048
vectors:
    .rept 5
    b fail
    .balign 128
    .endr
    b irq
    .balign 128
    .rept 10
    b fail
    .balign 128
    .endr

irq:
    sub sp, sp, #800
    stp x0, x1, [sp, #0]
    stp x2, x3, [sp, #16]
    stp x4, x5, [sp, #32]
    stp x6, x7, [sp, #48]
    stp x8, x9, [sp, #64]
    stp x10, x11, [sp, #80]
    stp x12, x13, [sp, #96]
    stp x14, x15, [sp, #112]
    stp x16, x17, [sp, #128]
    stp x18, x19, [sp, #144]
    stp x20, x21, [sp, #160]
    stp x22, x23, [sp, #176]
    stp x24, x25, [sp, #192]
    stp x26, x27, [sp, #208]
    stp x28, x29, [sp, #224]
    str x30, [sp, #240]
    mrs x0, elr_el1
    mrs x1, spsr_el1
    stp x0, x1, [sp, #256]
    mrs x0, fpcr
    mrs x1, fpsr
    stp x0, x1, [sp, #272]
    stp q0, q1, [sp, #288]
    stp q2, q3, [sp, #320]
    stp q4, q5, [sp, #352]
    stp q6, q7, [sp, #384]
    stp q8, q9, [sp, #416]
    stp q10, q11, [sp, #448]
    stp q12, q13, [sp, #480]
    stp q14, q15, [sp, #512]
    stp q16, q17, [sp, #544]
    stp q18, q19, [sp, #576]
    stp q20, q21, [sp, #608]
    stp q22, q23, [sp, #640]
    stp q24, q25, [sp, #672]
    stp q26, q27, [sp, #704]
    stp q28, q29, [sp, #736]
    stp q30, q31, [sp, #768]
    ldr x0, =0x08010000
    ldr w1, [x0, #12]
    cmp w1, #30
    b.ne fail
    msr cntp_ctl_el0, xzr
    isb
    str w1, [x0, #16]
    dsb sy
    mov x0, sp
    bl ed_switchFrame
    cbz x0, task_b
    ldr x1, =__stack_a-800
    cmp x0, x1
    b.eq restore
    ldr x1, =__stack_b-800
    cmp x0, x1
    b.ne fail
restore:
    mov sp, x0
    ldp q0, q1, [sp, #288]
    ldp q2, q3, [sp, #320]
    ldp q4, q5, [sp, #352]
    ldp q6, q7, [sp, #384]
    ldp q8, q9, [sp, #416]
    ldp q10, q11, [sp, #448]
    ldp q12, q13, [sp, #480]
    ldp q14, q15, [sp, #512]
    ldp q16, q17, [sp, #544]
    ldp q18, q19, [sp, #576]
    ldp q20, q21, [sp, #608]
    ldp q22, q23, [sp, #640]
    ldp q24, q25, [sp, #672]
    ldp q26, q27, [sp, #704]
    ldp q28, q29, [sp, #736]
    ldp q30, q31, [sp, #768]
    ldp x0, x1, [sp, #272]
    msr fpcr, x0
    msr fpsr, x1
    ldp x0, x1, [sp, #256]
    msr elr_el1, x0
    msr spsr_el1, x1
    ldr x30, [sp, #240]
    ldp x0, x1, [sp, #0]
    ldp x2, x3, [sp, #16]
    ldp x4, x5, [sp, #32]
    ldp x6, x7, [sp, #48]
    ldp x8, x9, [sp, #64]
    ldp x10, x11, [sp, #80]
    ldp x12, x13, [sp, #96]
    ldp x14, x15, [sp, #112]
    ldp x16, x17, [sp, #128]
    ldp x18, x19, [sp, #144]
    ldp x20, x21, [sp, #160]
    ldp x22, x23, [sp, #176]
    ldp x24, x25, [sp, #192]
    ldp x26, x27, [sp, #208]
    ldp x28, x29, [sp, #224]
    add sp, sp, #800
    eret

.macro wait_tick base, top
    mrs x0, cntfrq_el0
    lsr x0, x0, #6
    msr cntp_tval_el0, x0
    mov x0, #1
    msr cntp_ctl_el0, x0
    isb
    mov x0, #\base
    fmov d0, x0
    fmov d31, x0
    mov x0, #\base+1
    mov x1, #\base+2
    mov x2, #\base+3
    mov x3, #\base+4
    mov x4, #\base+5
    mov x5, #\base+6
    mov x6, #\base+7
    mov x7, #\base+8
    mov x8, #\base+9
    mov x9, #\base+10
    mov x10, #\base+11
    mov x11, #\base+12
    mov x12, #\base+13
    mov x13, #\base+14
    mov x14, #\base+15
    mov x15, #\base+16
    mov x16, #\base+17
    mov x17, #\base+18
    mov x18, #\base+19
    mov x19, #\base+20
    mov x20, #\base+21
    mov x21, #\base+22
    mov x22, #\base+23
    mov x23, #\base+24
    mov x24, #\base+25
    mov x25, #\base+26
    mov x26, #\base+27
    mov x27, #\base+28
    mov x28, #\base+29
    mov x29, #\base+30
    mov x30, #\base+31
    cmp xzr, xzr
    // Wake with IRQ masked, then unmask a pending interrupt. This avoids
    // the race between unmasking and executing WFI.
    wfi
    msr daifclr, #2
    isb
    nop
    msr daifset, #2
    b.ne fail
    cmp x0, #\base+1
    b.ne fail
    cmp x1, #\base+2
    b.ne fail
    cmp x2, #\base+3
    b.ne fail
    cmp x3, #\base+4
    b.ne fail
    cmp x4, #\base+5
    b.ne fail
    cmp x5, #\base+6
    b.ne fail
    cmp x6, #\base+7
    b.ne fail
    cmp x7, #\base+8
    b.ne fail
    cmp x8, #\base+9
    b.ne fail
    cmp x9, #\base+10
    b.ne fail
    cmp x10, #\base+11
    b.ne fail
    cmp x11, #\base+12
    b.ne fail
    cmp x12, #\base+13
    b.ne fail
    cmp x13, #\base+14
    b.ne fail
    cmp x14, #\base+15
    b.ne fail
    cmp x15, #\base+16
    b.ne fail
    cmp x16, #\base+17
    b.ne fail
    cmp x17, #\base+18
    b.ne fail
    cmp x18, #\base+19
    b.ne fail
    cmp x19, #\base+20
    b.ne fail
    cmp x20, #\base+21
    b.ne fail
    cmp x21, #\base+22
    b.ne fail
    cmp x22, #\base+23
    b.ne fail
    cmp x23, #\base+24
    b.ne fail
    cmp x24, #\base+25
    b.ne fail
    cmp x25, #\base+26
    b.ne fail
    cmp x26, #\base+27
    b.ne fail
    cmp x27, #\base+28
    b.ne fail
    cmp x28, #\base+29
    b.ne fail
    cmp x29, #\base+30
    b.ne fail
    cmp x30, #\base+31
    b.ne fail
    fmov x0, d0
    cmp x0, #\base
    b.ne fail
    fmov x0, d31
    cmp x0, #\base
    b.ne fail
    ldr x0, =\top
    cmp sp, x0
    b.ne fail
.endm

task_a:
    wait_tick 100, __stack_a
    adr x0, resumed
    mov w1, #1
    str w1, [x0]
    wait_tick 300, __stack_a
    b fail
task_b:
    ldr x0, =__stack_b
    mov sp, x0
    wait_tick 200, __stack_b
    adr x0, resumed
    ldr w1, [x0]
    cbz w1, fail
    ldr x0, =__guard_a
    ldr x1, [x0]
    mov x2, #0x1234
    cmp x1, x2
    b.ne fail
    ldr x0, =__guard_b
    ldr x1, [x0]
    mov x2, #0x5678
    cmp x1, x2
    b.ne fail
    mov x0, #0x09000000
    mov w1, #79
    str w1, [x0]
    mov w1, #75
    str w1, [x0]
    mov w1, #10
    str w1, [x0]
halt:
    wfi
    b halt
fail:
    mov x0, #0x09000000
    mov w1, #33
    str w1, [x0]
    b halt
    .ltorg
.section .bss
.balign 4
resumed: .zero 4
