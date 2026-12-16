#include "timing.h"

extern uint32_t ed_sample(uint32_t seed, int32_t steps);

static uint32_t reference(uint32_t seed, int steps, int count) {
    uint32_t sum = 0;
    for (int i = 0; i < count; ++i) {
        uint32_t x = seed;
        for (int j = 0; j < steps; ++j)
            x = x * (2u * i + 3u) + seed + i;
        sum += x;
    }
    return sum;
}

int main(void) {
    const int count = parameter("EIDOS_BENCH_N");
    const int warm = parameter("EIDOS_BENCH_WARMUP");
    const int samples = parameter("EIDOS_BENCH_REPEATS");
    const uint64_t hz = frequency();
    if (ed_sample(7, 0) != reference(7, 0, count)) return 1;
    for (int i = -warm; i < samples; ++i) {
        uint32_t seed = UINT32_C(2654435761) * (uint32_t)(i + warm + 1);
        int steps = 4096 + (seed & 7);
        uint64_t start = now();
        uint32_t value = ed_sample(seed, steps);
        uint64_t elapsed = now() - start;
        if (reference(seed, steps, count) != value) return 2;
        if (i >= 0)
            printf("%d\t%" PRIu32 "\t%d\t%" PRIu32 "\t%" PRIu64 "\t%" PRIu64 "\n",
                   i, seed, steps, value, elapsed, hz);
    }
    return 0;
}
