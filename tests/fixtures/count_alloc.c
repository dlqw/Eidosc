#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>

static _Atomic size_t allocated;
static _Atomic size_t released;
#ifdef MEASURE_RETAINS
static _Atomic size_t retained;
void counted_retain(void) { ++retained; }
#endif

static void report(void) {
#ifdef MEASURE_RETAINS
    fprintf(stderr, "%zu %zu %zu\n", allocated, released, retained);
#else
    fprintf(stderr, "%zu %zu\n", allocated, released);
#endif
}

// The zero-allocation case must still produce an observation.
__attribute__((constructor)) static void start_counting(void) {
    if (atexit(report) != 0) abort();
}

void *counted_alloc(size_t size) {
    void *p = malloc(size);
    if (p != NULL) ++allocated;
    return p;
}

void counted_free(void *p) {
    if (p != NULL) ++released;
    free(p);
}
