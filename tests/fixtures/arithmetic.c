#include <stdint.h>
#include <stdio.h>

typedef struct { int8_t first, second, saturated; } Signed;
typedef struct { uint8_t first, second, saturated; } Unsigned;

#define DECLARE(prefix, type, result) \
    extern result ed_##prefix##Add(type, type); \
    extern result ed_##prefix##Sub(type, type); \
    extern result ed_##prefix##Mul(type, type)
DECLARE(signed, int8_t, Signed);
DECLARE(unsigned, uint8_t, Unsigned);

// Two different fallbacks distinguish None from every possible Some value.
static int agrees(int first, int second, int saturated, int exact, int lo, int hi) {
    int clamped = exact < lo ? lo : exact > hi ? hi : exact;
    int fits = clamped == exact;
    return first == (fits ? exact : 0) && second == (fits ? exact : 1)
        && saturated == clamped;
}

#define VERIFY(prefix, op, symbol, lo, hi) do { \
    const int exact = x symbol y; \
    if (!agrees(value.first, value.second, value.saturated, exact, lo, hi)) { \
        fprintf(stderr, #prefix #op " mismatch at (%d,%d)\n", x, y); \
        return 0; \
    } \
} while (0)
#define CASE(result, prefix, op, symbol, lo, hi) do { \
    result value = ed_##prefix##op(x, y); \
    VERIFY(prefix, op, symbol, lo, hi); \
} while (0)
#define DOMAIN(result, prefix, lo, hi) \
    for (int x = lo; x <= hi; ++x) for (int y = lo; y <= hi; ++y) { \
        CASE(result, prefix, Add, +, lo, hi); \
        CASE(result, prefix, Sub, -, lo, hi); \
        CASE(result, prefix, Mul, *, lo, hi); \
    }

int verify_arithmetic(void) {
    DOMAIN(Signed, signed, INT8_MIN, INT8_MAX)
    DOMAIN(Unsigned, unsigned, 0, UINT8_MAX)
    return 1;
}
