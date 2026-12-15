#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

extern void *eidos_rt_open(const unsigned char *, size_t, uint32_t);
extern void eidos_rt_close(void *);
extern intptr_t eidos_rt_read_block(void *, unsigned char *, size_t);

intptr_t fail_second_read(void *file, unsigned char *dst, size_t n) {
    static unsigned calls;
    return ++calls == 2 ? -1 : eidos_rt_read_block(file, dst, n);
}

static size_t attempts, opened, closed;
static void report(void) {
    fprintf(stderr, "%zu %zu %zu\n", attempts, opened, closed);
}

void *observed_open(const unsigned char *path, size_t len, uint32_t write) {
    if (attempts++ == 0 && atexit(report) != 0) abort();
    void *handle = eidos_rt_open(path, len, write);
    if (handle != NULL) ++opened;
    return handle;
}

void observed_close(void *handle) {
    if (handle == NULL || closed == opened) abort();
    eidos_rt_close(handle);
    ++closed;
}
