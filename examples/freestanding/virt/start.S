// Provide the AAPCS64 stack before entering the Eidos function.
.section .text.start, "ax"
.global _start
_start:
    ldr x0, =__stack_top
    mov sp, x0
    bl ed_boot
1:  wfi
    b 1b
