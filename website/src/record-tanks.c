#include <stdint.h>
#include <stdio.h>
#include <string.h>

// Substitute the terminal only. Record the cells emitted by Tui.run in --demo.
static char screen[80 * 24 + 1];
static int frames;

int32_t tui_open(int32_t w, int32_t h, int32_t ms) {
    if (w != 80 || h != 24) return 0;
    printf("%d %d %d\n", w, h, ms);
    return 1;
}

int32_t tui_wait(void) {
    return frames >= 1000 || strstr(screen, "RELAY SECURED") ? -1 : 0;
}

int32_t tui_key(void) { return 0; }

void tui_write(int32_t i, int32_t cell) {
    if (i < 0 || i >= 80 * 24) return;
    screen[i] = (char)(cell & 255);
    printf("%03x%06x", (unsigned)i, (unsigned)cell);
}

void tui_flush(void) {
    putchar('\n');
    frames++;
}

void tui_close(void) {}
void tui_ascii(int32_t ch) { putchar(ch); }
