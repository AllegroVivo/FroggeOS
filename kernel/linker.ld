ENTRY(_start)

SECTIONS {
    . = 0x10000;

    .text : {
        *(.text._start)
        *(.text .text.*)
    }

    .rodata : { 
        *(.rodata .rodata.*)
        /* Every command declared by the `command!` macro */
        . = ALIGN(8);
        __commands_start = .;
        KEEP(*(.commands))
        __commands_end = .; 
    }

    .data : { 
        *(.data .data.*)
        *(.bss .bss.*)
        *(COMMON)
     }
}