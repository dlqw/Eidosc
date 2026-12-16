#include <stdint.h>
#include <stdlib.h>
#include <stdbool.h>

static size_t allocated, freed, attempts, closed, depth;
static unsigned char handles[2];
extern bool ed_exercise(void);

void *observed_alloc(size_t size) {
    void *p = malloc(size);
    if (!p) abort();
    ++allocated;
    return p;
}

void observed_free(void *p) {
    if (p) ++freed;
    free(p);
}

void *observed_open(const unsigned char *path, uint64_t n, uint32_t write) {
    ++attempts;
    if (n != 1 || depth >= 2 || write != depth) abort();
    if (path[0] == 'x') return NULL;
    if (path[0] != (write ? 'w' : 'r')) abort();
    return &handles[depth++];
}

void observed_close(void *p) {
    if (!depth || p != &handles[depth-1]) abort();
    --depth;
    ++closed;
}

int32_t verify_scopes(void) {
    for (int i = 0; i < 64; ++i) {
        attempts = closed = 0;
        if (!ed_exercise() || depth || attempts != 7 || closed != 5 ||
            !allocated || allocated != freed) return 0;
    }
    return 1;
}
