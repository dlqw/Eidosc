// Keep timing and the independent checksum outside each compiled kernel.
#include "timing.h"
#ifdef HASKELL
#include <HsFFI.h>
#endif

extern uint32_t ed_repeatTwice(int32_t n, uint32_t seed);
extern uint32_t ed_readings(int32_t n, uint32_t seed);

extern uint32_t ed_repeatLocal(int32_t n, uint32_t seed);

extern uint32_t ed_readingsDirect(int32_t n, uint32_t seed);
extern uint32_t ed_rangeChecksum(int32_t n, uint32_t seed);

enum scenario { TWICE, READINGS, LOCAL, CHECKSUM };

static uint32_t reference(enum scenario test, int n, uint32_t seed) {
    if (test == CHECKSUM) {
        /* Evaluate the expanded polynomial in reverse order. */
        uint32_t power = 1, sum = 0;
        for (uint32_t i = (uint32_t)n; i; --i) {
            sum += (i - 1u) * power;
            power *= 31u;
        }
        return sum + power * seed;
    }
    if (test == LOCAL) {
        for (uint32_t i = (uint32_t)n; i != 0; --i)
            seed = seed * (seed + 3u) + 2u * i;
        return seed;
    }
    if (test == READINGS) {
        uint64_t count = (uint64_t)n;
        return (uint32_t)(count * seed + count * (count - 1) / 2);
    }
    for (int i = 0; i < n; ++i)
        seed = seed * 1664525u + 1017233273u;
    return seed;
}

typedef uint32_t (*Kernel)(int32_t, uint32_t);

/* A closed-form reduction can finish in less than a timer tick. Keep every
   observed result for verification outside the timed region. Kernels are
   separately compiled, without LTO or a purity attribute at this call. */
enum { MAX_BATCH = 65536 };
static uint32_t observed[MAX_BATCH];

static uint64_t measure(Kernel kernel, int n, uint32_t seed, size_t batch) {
    uint64_t start = now();
    for (size_t j = 0; j < batch; ++j)
        observed[j] = kernel(n, seed);
    return now() - start;
}

int bench_main(void) {
    const int n = parameter("EIDOS_BENCH_N");
    const int warm = parameter("EIDOS_BENCH_WARMUP");
    const int repeats = parameter("EIDOS_BENCH_REPEATS");
    const uint64_t rate = frequency();
    static const struct {
        enum scenario test;
        const char *name;
        Kernel kernel;
    } cases[] = {
        {TWICE, "repeatTwice", ed_repeatTwice},
        {READINGS, "readings", ed_readings},
        {LOCAL, "repeatLocal", ed_repeatLocal},
        {READINGS, "readingsDirect", ed_readingsDirect},
        {CHECKSUM, "rangeChecksum", ed_rangeChecksum},
    };
    for (size_t c = 0; c < sizeof(cases) / sizeof(cases[0]); ++c) {
        const char *name = cases[c].name;
        size_t batch = 1;
        for (int i = -warm-1; i < repeats; ++i) {
            uint32_t seed = 0x935a4b19u + (uint32_t)i * 2654435761u;
            uint32_t expected = reference(cases[c].test, n, seed);
            uint64_t elapsed;
            for (;;) {
                elapsed = measure(cases[c].kernel, n, seed, batch);
                for (size_t j = 0; j < batch; ++j) {
                    if (observed[j] != expected) {
                        fprintf(stderr, "%s sample %d call %zu: expected %" PRIu32 ", got %" PRIu32 "\n",
                                name, i, j, expected, observed[j]);
                        return 1;
                    }
                }
                if (i >= 0 || batch == MAX_BATCH || elapsed >= rate / 20000) break;
                batch *= 2;
            }
            if (i >= 0)
                printf("%s %d %" PRIu32 " %" PRIu32 " %" PRIu64 " %" PRIu64 " %zu\n",
                       name, i, seed, observed[0], elapsed, rate, batch);
        }
    }
    return 0;
}

#ifndef RUST_DRIVER
int main(int argc, char **argv) {
#ifdef HASKELL
    hs_init(&argc, &argv);
#endif
    int result = bench_main();
#ifdef HASKELL
    hs_exit();
#endif
    return result;
}
#endif
