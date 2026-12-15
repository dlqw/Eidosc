// Count requested bytes, excluding measurement bookkeeping and CRT overhead.
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>

extern uint32_t ed_unique(int32_t size);
extern uint32_t ed_shared(int32_t size);
typedef union { max_align_t alignment; size_t bytes; } Prefix;
typedef struct {
    size_t allocations, frees, retains, decrements, reused, live, peak;
} Counts;
static Counts counts;

void *measured_alloc(size_t bytes) {
    if (bytes > SIZE_MAX - sizeof(Prefix)) abort();
    Prefix *p = malloc(sizeof(Prefix) + bytes);
    if (!p) abort();
    p->bytes = bytes;
    ++counts.allocations;
    counts.live += bytes;
    if (counts.live > counts.peak) counts.peak = counts.live;
    return p + 1;
}

void measured_free(void *address) {
    if (!address) return;
    Prefix *p = (Prefix *)address - 1;
    ++counts.frees;
    if (p->bytes > counts.live) abort();
    counts.live -= p->bytes;
    free(p);
}
void measured_inc(void) { ++counts.retains; }
void measured_dec(void) { ++counts.decrements; }
void measured_reuse(void) { ++counts.reused; }

static uint32_t checksum(int32_t n, int shared) {
    uint32_t sum = 0, original = 0;
    for (uint32_t i = (uint32_t)n; i > 0; --i) {
        sum = sum * 31u + i + 1u + (i == 1);
        original = original * 31u + ((uint32_t)n + 1u - i);
    }
    return sum + (shared ? original : 0);
}

int main(int argc, char **argv) {
    if (argc != 3) return 1;
    int n = atoi(argv[1]);
    if (n < 1 || n > 100000000) return 1;
    for (int shared = 0; shared < 2; ++shared) {
        counts = (Counts){0};
        uint32_t result = shared ? ed_shared(n) : ed_unique(n);
        if (result != checksum(n, shared) || counts.live || counts.frees != counts.allocations)
            return 2;
        if (atoi(argv[2]) == 0 && counts.reused != 0) return 3;
        if (atoi(argv[2]) != 0 && !shared && counts.reused != (size_t)n + 1) return 4;
        double fraction = (double)counts.reused / (double)(counts.reused + counts.allocations);
        printf("%d\t%s\t%s\t%zu\t%zu\t%zu\t%zu\t%zu\t%.9f\t%zu\n",
            n, argv[2], shared ? "shared" : "unique", counts.allocations, counts.frees,
            counts.retains, counts.decrements, counts.reused, fraction, counts.peak);
    }
    return 0;
}