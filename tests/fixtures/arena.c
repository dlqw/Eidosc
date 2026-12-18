#include "../../runtime/eidos_host.h"
#include <assert.h>

extern int32_t ed_total(int32_t);
#ifdef EIDOS_MEMORY_TEST
_Alignas(16) unsigned char eidos_test_region[16];
extern int32_t ed_memory_test(void);
#endif

static void check_resize(void) {
    unsigned char *first = eidos_host_alloc(17);
    unsigned char *guard = eidos_host_alloc(1);
    assert(first && guard);
    assert(!((uintptr_t)first % 16) && !((uintptr_t)guard % 16));
    *guard = 93;
    for (size_t i = 0; i < 17; ++i) first[i] = (unsigned char)i;

    /* The next block prevents in-place growth. */
    unsigned char *larger = eidos_host_realloc(first, 81);
    assert(larger && larger != first && !((uintptr_t)larger % 16));
    assert(!eidos_host_realloc(larger, SIZE_MAX));
    assert(!eidos_host_realloc(larger, 65536));
    for (size_t i = 0; i < 17; ++i) assert(larger[i] == i);
    assert(*guard == 93);
    assert(eidos_host_realloc(larger, 16) == larger);
    assert(eidos_host_realloc(larger, 32) == larger);
    eidos_host_free(guard);
    eidos_host_free(larger);
}

int main(void) {
#ifdef EIDOS_MEMORY_TEST
    assert(ed_memory_test() == 1);
    assert(eidos_test_region[15] == 93);
    assert(eidos_host_putchar(42) == 42);
#endif
    assert(!eidos_host_alloc(0));
    assert(!eidos_host_alloc(SIZE_MAX));
    eidos_host_free(NULL);
    unsigned char *p = eidos_host_realloc(NULL, 1);
    assert(p);
    *p = 77;
    assert(!eidos_host_realloc(p, 0) && *p == 77);
    eidos_host_free(p);
    for (int i = 0; i < 4096; ++i) {
        assert(ed_total(i) == i + 2);
        check_resize();
    }
    void *whole = eidos_host_alloc(65536);
    assert(whole && !eidos_host_alloc(1));
    eidos_host_free(whole);
    return 0;
}
