#include <stdint.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#include <windows.h>
static DWORD caller;
static int worker(void) { return GetCurrentThreadId() != caller; }
#else
#include <pthread.h>
static pthread_t caller;
static int worker(void) { return !pthread_equal(caller,pthread_self()); }
#endif

extern int32_t ed_concurrent(int32_t);
static _Atomic size_t allocated, freed, remote;

void *observed_alloc(size_t size) {
    void *p = malloc(size);
    if (!p) abort();
    ++allocated;
    if (worker()) ++remote;
    return p;
}
void observed_free(void *p) {
    if (p) ++freed;
    free(p);
}

int32_t verify_parallel(void) {
#ifdef _WIN32
    caller = GetCurrentThreadId();
#else
    caller = pthread_self();
#endif
    for (int round = 0; round < 65; ++round) {
        int n = round == 0 ? 1000000 : 4096 + round;
        if (ed_concurrent(n) != 3*n + 2 || allocated != freed) {
            fprintf(stderr,"round %d: allocated %zu, freed %zu\n",round,
                    atomic_load(&allocated),atomic_load(&freed));
            return 0;
        }
    }
    return remote != 0;
}
