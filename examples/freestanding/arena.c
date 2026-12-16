/* A single-threaded host without libc. A positive span marks the start
   of an allocation. The next span can only begin after that allocation. */
#include "../../runtime/eidos_host.h"

enum { ALIGNMENT = 16, UNITS = 4096 };
static _Alignas(ALIGNMENT) unsigned char storage[UNITS * ALIGNMENT];
static uint16_t spans[UNITS];

_Noreturn void eidos_host_abort(void) {
    __builtin_trap();
}

static size_t units(size_t bytes) {
    if (!bytes || bytes > sizeof storage) return 0;
    return (bytes + ALIGNMENT - 1) / ALIGNMENT;
}

void *eidos_host_alloc(size_t bytes) {
    size_t need = units(bytes);
    if (!need) return NULL;
    size_t run = 0;
    for (size_t i = 0; i < UNITS;) {
        if (spans[i]) {
            run = 0;
            i += spans[i];
        } else {
            ++i;
            if (++run == need) {
                spans[i - run] = (uint16_t)run;
                return storage + (i - run) * ALIGNMENT;
            }
        }
    }
    return NULL;
}

static size_t index_of(void *block) {
    return ((unsigned char *)block - storage) / ALIGNMENT;
}

void eidos_host_free(void *block) {
    if (block) spans[index_of(block)] = 0;
}

void *eidos_host_realloc(void *block, size_t bytes) {
    if (!block) return eidos_host_alloc(bytes);
    size_t need = units(bytes);
    if (!need) return NULL;
    size_t start = index_of(block);
    size_t old = spans[start];
    size_t end = start + old;
    while (end < start + need && end < UNITS && !spans[end]) ++end;
    if (end >= start + need) {
        spans[start] = (uint16_t)need;
        return block;
    }
    unsigned char *replacement = eidos_host_alloc(bytes);
    if (!replacement) return NULL;
    for (size_t i = 0; i < old * ALIGNMENT; ++i)
        replacement[i] = ((unsigned char *)block)[i];
    eidos_host_free(block);
    return replacement;
}
