#include <stdint.h>
#include <stdlib.h>

static inline uint32_t increment(uint32_t x) { return x + 1u; }

uint32_t ed_repeatTwice(int32_t n, uint32_t seed) {
    for (int32_t i = 0; i < n; ++i)
        seed = increment(increment(seed)) * 1664525u + 1013904223u;
    return seed;
}

uint32_t ed_readings(int32_t n, uint32_t seed) {
    uint32_t *xs = malloc((size_t)n * sizeof(*xs));
    if (n && !xs) abort();
    for (int32_t i = 0; i < n; ++i) xs[i] = (uint32_t)i;
    for (int32_t i = 0; i < n; ++i) xs[i] += seed;
    uint32_t sum = 0;
    for (int32_t i = 0; i < n; ++i) sum += xs[i];
    free(xs);
    return sum;
}

uint32_t ed_repeatLocal(int32_t n, uint32_t seed) {
    for (; n > 0; --n) {
        uint32_t first = seed * seed + (uint32_t)n;
        uint32_t second = seed * 3u + (uint32_t)n;
        seed = first + second;
    }
    return seed;
}


uint32_t ed_readingsDirect(int32_t n, uint32_t seed) {
    uint32_t sum = 0;
    for (int32_t i = 0; i < n; ++i) sum += (uint32_t)i + seed;
    return sum;
}

uint32_t ed_rangeChecksum(int32_t n, uint32_t seed) {
    for (int32_t i = 0; i < n; ++i) seed = seed * 31u + (uint32_t)i;
    return seed;
}
