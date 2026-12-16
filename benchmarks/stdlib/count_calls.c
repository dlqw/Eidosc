// Only the optimized application object is redirected to these counters.
// The four workloads are single-threaded. Runtime and C library calls stay
// unmodified, so this does not count e.g. internal fopen allocations.
#include <stdio.h>
#include <stdlib.h>

static size_t allocated, released, resized;
static void report(void) {
    fprintf(stderr, "%zu %zu %zu\n", allocated, released, resized);
}

__attribute__((constructor)) static void init(void) {
    if (atexit(report) != 0) abort();
}

void *counted_malloc(size_t bytes) {
    void *value = malloc(bytes);
    if (value) ++allocated;
    return value;
}

void *counted_calloc(size_t count, size_t bytes) {
    void *value = calloc(count, bytes);
    if (value) ++allocated;
    return value;
}

void counted_free(void *value) {
    if (value) ++released;
    free(value);
}

void *counted_realloc(void *value, size_t bytes) {
    if (!value) return counted_malloc(bytes);
    if (!bytes) abort(); // No workload requests implementation-defined realloc(p, 0).
    ++resized;
    return realloc(value, bytes);
}
