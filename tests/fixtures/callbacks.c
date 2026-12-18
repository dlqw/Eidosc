#include <stdint.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <stdio.h>
#ifdef _WIN32
#include <windows.h>
#include <process.h>
#define YIELD() SwitchToThread()
#elif defined(EIDOS_STANDALONE_TEST)
// The Linux cross regression links only this test object and the Eidos
// runtime. Use its thread ABI and keep the same concurrent assertions.
#define YIELD() __atomic_signal_fence(__ATOMIC_SEQ_CST)
#define abort() __builtin_trap()
#else
#include <pthread.h>
#include <sched.h>
#define YIELD() sched_yield()
#endif

typedef struct { bool ok; int32_t result; } Status;
extern bool ed_install(int32_t);
extern bool ed_scoped(int32_t);
extern bool ed_reject(int32_t);
extern Status ed_dispatch(uint64_t, int32_t);
extern bool ed_forget(uint64_t);
extern bool ed_wrongType(uint64_t);
extern bool ed_wrongEffect(uint64_t);

static _Atomic size_t allocations, releases;
static _Atomic int phase;
static uint64_t saved;
static Status answer;

static _Atomic bool fail_next;
void arm_failure(void) { atomic_store(&fail_next, true); }
#ifndef EIDOS_STANDALONE_TEST
void *observed_alloc(size_t size) {
    if (atomic_exchange(&fail_next, false)) return NULL;
    void *p = malloc(size);
    if (p) ++allocations;
    return p;
}
void observed_free(void *p) {
    if (p) ++releases;
    free(p);
}
#endif

bool save_token(uint64_t token) {
    saved = token;
    return token != 0;
}

int32_t checkpoint(int32_t x) {
    if (x == -1) {
        atomic_store(&phase, 1);
        while (atomic_load(&phase) == 1) YIELD();
    } else if (x == -2) {
        // A callback can remove itself without deadlocking on the table.
        if (!ed_forget(saved)) return -100;
    }
    return x;
}

#ifdef _WIN32
typedef HANDLE Thread;
#define THREAD_FN(name) static unsigned __stdcall name(void *arg)
static Thread start(unsigned (__stdcall *fn)(void *)) {
    Thread thread = (HANDLE)_beginthreadex(NULL, 0, fn, NULL, 0, NULL);
    if (!thread) abort();
    return thread;
}
static void join(Thread thread) {
    if (WaitForSingleObject(thread, INFINITE) != WAIT_OBJECT_0) abort();
    CloseHandle(thread);
}
#elif defined(EIDOS_STANDALONE_TEST)
typedef uintptr_t Thread;
extern Thread eidos_launch(void *(*)(void *), void *);
extern void eidos_join(Thread);
#define THREAD_FN(name) static void *name(void *arg)
static Thread start(void *(*fn)(void *)) {
    Thread thread = eidos_launch(fn, NULL);
    if (!thread) abort();
    return thread;
}
static void join(Thread thread) {
    eidos_join(thread);
}
#else
typedef pthread_t Thread;
#define THREAD_FN(name) static void *name(void *arg)
static Thread start(void *(*fn)(void *)) {
    Thread thread;
    if (pthread_create(&thread, NULL, fn, NULL)) abort();
    return thread;
}
static void join(Thread thread) {
    if (pthread_join(thread, NULL)) abort();
}
#endif

THREAD_FN(worker) {
    (void)arg;
    answer = ed_dispatch(saved, -1);
    atomic_store(&phase, 3);
    return 0;
}

static Thread pending;
bool start_scoped(uint64_t token) {
    saved = token;
    atomic_store(&phase, 0);
    pending = start(worker);
    while (!atomic_load(&phase)) YIELD();
    if (atomic_load(&phase) != 1) abort();
    return true;
}

static bool run_scoped(int32_t n) {
    if (!ed_scoped(n)) abort();
    // The token has expired, but the worker still needs its private edge.
    bool gone = !ed_dispatch(saved, 7).ok && !ed_forget(saved);
    atomic_store(&phase, 2);
    join(pending);
    return gone && answer.ok && answer.result == n && allocations == releases;
}

static bool run_concurrent(int32_t n) {
    if (!ed_install(n)) return false;
    atomic_store(&phase, 0);
    Thread thread = start(worker);
    while (!atomic_load(&phase)) YIELD();
    bool ok = atomic_load(&phase) == 1 && ed_forget(saved)
        && !ed_dispatch(saved, 7).ok && !ed_forget(saved);
    atomic_store(&phase, 2);
    join(thread);
    return ok && answer.ok && answer.result == n && allocations == releases;
}

enum { THREADS = 4 };
static _Atomic int entered, finished, removed;
THREAD_FN(contend) {
    (void)arg;
    ++entered;
    while (entered != THREADS) YIELD();
    for (int i = 0; i < 2048; ++i) {
        Status result = ed_dispatch(saved, i);
        if (!result.ok || result.result != i+42) abort();
    }
    ++finished;
    while (finished != THREADS) YIELD();
    if (ed_forget(saved)) ++removed;
    return 0;
}

static bool run_contended(void) {
    if (!ed_install(41)) return false;
    Thread threads[THREADS];
    for (int i = 0; i < THREADS; ++i) threads[i] = start(contend);
    for (int i = 0; i < THREADS; ++i) join(threads[i]);
    return removed == 1 && !ed_dispatch(saved, 5).ok;
}

#ifdef EIDOS_STANDALONE_TEST
#define CHECK(x) do { if (!(x)) return 0; } while (0)
#else
#define CHECK(x) do { if (!(x)) { fprintf(stderr, "callback check failed on line %d\n", __LINE__); return 0; } } while (0)
#endif

int32_t verify_callbacks(void) {
#ifdef OBSERVE_RC
    CHECK(!ed_reject(17) && !fail_next && allocations > 0 && allocations == releases);
#endif
    CHECK(run_contended());
    CHECK(!ed_dispatch(0, 0).ok && !ed_forget(UINT64_MAX));
    CHECK(ed_install(41));
    uint64_t stale = saved;
    CHECK(!ed_wrongType(saved) && !ed_wrongEffect(saved));
    Status self = ed_dispatch(saved, -2);
    CHECK(self.ok && self.result == 40 && !ed_forget(saved));
    // Keep collisions live and unlink from the middle, head and tail.
    uint64_t ids[1024];
    for (int i=0; i<1024; ++i) {
        CHECK(ed_install(i));
        ids[i] = saved;
        CHECK(!ed_dispatch(stale, i).ok);
    }
    for (int i=0; i<1024; ++i) {
        int k = (i * 593) % 1024;
        Status s = ed_dispatch(ids[k], 9);
        CHECK(s.ok && s.result == k+10 && ed_forget(ids[k]));
        CHECK(!ed_dispatch(ids[k], 7).ok);
    }
    for (int n=0; n<64; ++n) {
        CHECK(run_concurrent(n));
        CHECK(run_scoped(n));
    }
    return allocations == releases;
}
