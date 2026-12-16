// Observe only allocations made by the generated Eidos object. The host
// runtime and CRT retain their original allocators and must never free a
// pointer into this instrumented domain.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef USE_MIMALLOC
extern void *mi_malloc(size_t);
extern void *mi_realloc(void *, size_t);
extern void mi_free(void *);
#define allocate mi_malloc
#define resize mi_realloc
#define release mi_free
#else
#define allocate malloc
#define resize realloc
#define release free
#endif

typedef struct {
    uint64_t cookie;
    DWORD owner;
    DWORD reserved;
} Prefix;
_Static_assert(sizeof(Prefix) == 16, "Maintain the allocator's alignment");

static const uint64_t magic = UINT64_C(0x7ea66469646f7321);
static volatile LONG64 allocations, frees, resizes, cross_thread;

static Prefix *checked(void *p) {
    Prefix *prefix = (Prefix *)p - 1;
    if (prefix->cookie != magic) abort();
    return prefix;
}

void *probe_malloc(size_t n) {
    if (n > SIZE_MAX - sizeof(Prefix)) return NULL;
    Prefix *prefix = allocate(n + sizeof(Prefix));
    if (!prefix) return NULL;
    prefix->cookie = magic;
    prefix->owner = GetCurrentThreadId();
    InterlockedIncrement64(&allocations);
    return prefix + 1;
}

void *probe_calloc(size_t count, size_t width) {
    if (width && count > SIZE_MAX / width) return NULL;
    size_t n = count * width;
    void *p = probe_malloc(n);
    if (p) memset(p, 0, n);
    return p;
}

void probe_free(void *p) {
    if (!p) return;
    Prefix *prefix = checked(p);
    if (prefix->owner != GetCurrentThreadId()) InterlockedIncrement64(&cross_thread);
    prefix->cookie = 0;
    release(prefix);
    InterlockedIncrement64(&frees);
}

void *probe_realloc(void *p, size_t n) {
    if (!p) return probe_malloc(n);
    if (!n) {
        probe_free(p);
        return NULL;
    }
    if (n > SIZE_MAX - sizeof(Prefix)) return NULL;
    Prefix *prefix = resize(checked(p), n + sizeof(Prefix));
    if (!prefix) return NULL;
    prefix->owner = GetCurrentThreadId();
    InterlockedIncrement64(&resizes);
    return prefix + 1;
}

extern int probe_main(int argc, wchar_t **argv);

int wmain(int argc, wchar_t **argv) {
    int result = probe_main(argc, argv);
    fprintf(stderr, "%lld %lld %lld %lld\n", allocations, frees, resizes, cross_thread);
    return result;
}
