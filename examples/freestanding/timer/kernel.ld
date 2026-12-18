ENTRY(_start)
SECTIONS {
    . = image_base;
    .text : { KEEP(*(.text.start)) *(.text .text.*) }
    .rodata : { *(.rodata .rodata.*) }
    .data : { *(.data .data.*) }
    __load_end = .;
    .bss (NOLOAD) : {
        . = ALIGN(16);
        __zero_start = .;
        *(.bss .bss.*) *(COMMON)
        . = ALIGN(16);
        __zero_end = .;
        __guard_a = .;
        . += 16K;
        __stack_a = .;
        __guard_b = .;
        . += 16K;
        __stack_b = .;
    }
    __end = .;
    /DISCARD/ : { *(.eh_frame*) *(.comment) *(.note*) }
}
ASSERT(__end - image_base < 1M, "kernel image exceeds reserved memory")
