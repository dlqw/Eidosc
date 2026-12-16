#include "timing.h"
#include <string.h>

// Private representation probes, never an example of the public FFI.
extern float *bench_data(void *);
extern void bench_release(void *);
extern void *ed_adjust(float, float, void *);
extern void *ed_zeros(int32_t);
#ifdef EXPLICIT
extern void *ed_groups(float, float, void *);
extern void *ed_zeroGroups(int32_t);
#endif

static uint32_t fill(float *xs, float *expected, int n, uint32_t seed) {
    for (int i = 0; i < n; ++i) {
        seed = seed * 1664525u + 1013904223u;
        xs[i] = expected[i] = (float)(seed >> 8) * 0x1p-20f - 8.0f;
    }
    return seed;
}

static void check(void *xs, float *expected, int n, float gain, float bias, int steps) {
    for (int i = 0; i < n; ++i) {
        float value = expected[i];
        for (int j = 0; j < steps; ++j) {
            volatile float product = gain * value;
            value = product + bias;
        }
        expected[i] = value;
    }
    if (n && memcmp(bench_data(xs), expected, sizeof(float) * (size_t)n)) {
        fprintf(stderr, "floating point mismatch for %d elements, %d iterations\n", n, steps);
        abort();
    }
}

static int measure(int n) {
    int warm = parameter("EIDOS_BENCH_WARMUP");
    int repeats = parameter("EIDOS_BENCH_REPEATS");
    int steps = n < 16 ? 4096 : n < 65536 ? 65536 / n : 1;
    uint64_t hz = frequency();
    const float gain = 0x1.000002p0f;
    const float bias = -0x1.000002p-4f;
    float *expected = malloc((size_t)(n+1) * sizeof(float));
    if (!expected) return 1;
#ifdef EXPLICIT
    int prefix = n - n % 4;
    void *groups = ed_zeroGroups(prefix / 4);
#else
    int prefix = 0;
#endif
    int remaining = n - prefix;
    void *scalar = ed_zeros(remaining);
    for (int i = -warm-1; i < repeats; ++i) {
        uint32_t seed = 0x935a4b19u + (uint32_t)i * 2654435761u;
#ifdef EXPLICIT
        seed = fill(bench_data(groups), expected, prefix, seed);
#endif
        fill(bench_data(scalar), expected + prefix, remaining, seed);
        uint64_t start = now();
        for (int j = 0; j < steps; ++j) {
#ifdef EXPLICIT
            if (prefix) groups = ed_groups(gain, bias, groups);
            if (remaining || !prefix)
#endif
                scalar = ed_adjust(gain, bias, scalar);
        }
        uint64_t elapsed = now() - start;
#ifdef EXPLICIT
        check(groups, expected, prefix, gain, bias, steps);
#endif
        check(scalar, expected + prefix, remaining, gain, bias, steps);
        if (i >= 0) printf("%d %d %d %" PRIu64 " %" PRIu64 "\n", n, i, steps, elapsed, hz);
    }
    free(expected);
    bench_release(scalar);
#ifdef EXPLICIT
    bench_release(groups);
#endif
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 1) return measure(parameter("EIDOS_BENCH_N"));
    for (int i = 1; i < argc; ++i) {
        if (measure(parse_parameter(argv[i]))) return 1;
    }
    return 0;
}
