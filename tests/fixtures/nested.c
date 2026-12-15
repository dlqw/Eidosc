// Inject failures only at the platform thread creation boundary. All
// successful attempts use the real runtime and the original worker.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdatomic.h>

static _Atomic int attempts, failed, live, peak, finished;
static _Atomic size_t allocated, released;
static int fail_period;
extern int32_t ed_nested(int32_t depth);
extern int32_t outstanding_permits(void);
int32_t observed_cpus(void) { return 2; }

void *observed_alloc(size_t size) {
    void *p = malloc(size);
    if (p) ++allocated;
    return p;
}
void observed_free(void *p) {
    if (p) ++released;
    free(p);
}

static int start(void) {
    int attempt = ++attempts;
    if (fail_period && attempt % fail_period == 0) {
        ++failed;
        return 0;
    }
    int count = ++live;
    int old = peak;
    while (count > old && !atomic_compare_exchange_weak(&peak, &old, count)) {}
    return 1;
}
void observed_completion(void) {
    ++finished;
    --live;
}

#ifdef _WIN32
#include <process.h>
uintptr_t observed_create(void *security, unsigned stack,
                          unsigned (__stdcall *entry)(void *), void *ctx,
                          unsigned flags, unsigned *id) {
    if (!start()) return 0;
    uintptr_t handle = _beginthreadex(security, stack, entry, ctx, flags, id);
    if (!handle) abort();
    return handle;
}
#else
#include <errno.h>
#include <pthread.h>
int observed_create(pthread_t *thread, const pthread_attr_t *attr,
                    void *(*entry)(void *), void *ctx) {
    if (!start()) return EAGAIN;
    if (pthread_create(thread, attr, entry, ctx)) abort();
    return 0;
}
#endif

static int exercise(int period) {
    fail_period = period;
    attempts = failed = live = peak = finished = 0;
    const int depth = 6;
    int result = ed_nested(depth);
    if (result != 3 * depth + 3 || live != 0 || peak > 2 ||
        attempts != failed + finished || outstanding_permits() != 0 ||
        allocated == 0 || allocated != released)
        return 0;
    if (period == 1)
        return attempts == (1 << depth) - 1 && finished == 0;
    if (!period)
        return peak == 2 && failed == 0;
    return failed > 0 && finished > 0;
}

int32_t verify_nested(void) {
    for (int i = 0; i < 12; ++i) {
        if (!exercise(1) || !exercise(2) || !exercise(0)) {
            fprintf(stderr, "period %d, attempted %d, failed %d, finished %d, peak %d, "
                    "live %d, permits %d, allocated %zu, released %zu\n",
                    fail_period, atomic_load(&attempts), atomic_load(&failed),
                    atomic_load(&finished), atomic_load(&peak), atomic_load(&live),
                    outstanding_permits(), atomic_load(&allocated), atomic_load(&released));
            return 0;
        }
    }
    return 1;
}
