#include <float.h>
#include <math.h>
#include <stdint.h>
#include <string.h>

typedef struct { float a, b, c, d; } Four;
extern Four ed_rounding(Four, float, float);

static uint32_t bits(float x) {
    uint32_t out;
    memcpy(&out, &x, sizeof out);
    return out;
}

static int compare(Four input, float gain, float bias) {
    Four actual = ed_rounding(input, gain, bias);
    float x[] = { input.a, input.b, input.c, input.d };
    float y[] = { actual.a, actual.b, actual.c, actual.d };
    for (int i = 0; i < 4; ++i) {
        volatile float product = gain * x[i];
        float expected = product + bias;
        if (isnan(expected) ? !isnan(y[i]) : bits(y[i]) != bits(expected))
            return 0;
    }
    return 1;
}

int verify_rounding(void) {
    return compare((Four){0.f, -0.f, INFINITY, -INFINITY}, 1.f, -0.f)
        && compare((Four){NAN, FLT_MAX, FLT_MIN, 0x1p-149f}, 0.f, -1.f)
        && compare((Four){0x1p-149f, -0x1p-149f, FLT_MAX, -FLT_MAX}, 2.f, 0.f)
        && compare((Four){1.f-FLT_EPSILON, 1.f, 2.f, 3.f}, 1.f+FLT_EPSILON, -1.f);
}