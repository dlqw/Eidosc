ENTRY(_start)
MEMORY {
    RAM (rwx) : ORIGIN = 0x40080000, LENGTH = 1M
}
SECTIONS {
    .text : { KEEP(*(.text.start)) *(.text .text.*) } > RAM
    .rodata : { *(.rodata .rodata.*) } > RAM
    .data : { *(.data .data.*) } > RAM
    .bss (NOLOAD) : { *(.bss .bss.*) *(COMMON) } > RAM
    .stack (NOLOAD) : { . = ALIGN(16); . += 16K; __stack_top = .; } > RAM
}
