#include <stdint.h>
#include <stdlib.h>

extern int32_t ed_traverse(int32_t n);

// Sample actual machine frames rather than assuming that a tail marker
// in the intermediate representation implies bounded stack usage.
typedef struct {
    uintptr_t low, high;
    size_t calls;
} Range;
static Range allocation, traversal, release;

static void record(Range *range, uintptr_t frame) {
    if (!range->calls || frame < range->low) range->low = frame;
    if (!range->calls || frame > range->high) range->high = frame;
    ++range->calls;
}

void observe_step(void) {
    record(&traversal, (uintptr_t)__builtin_frame_address(0));
}

#ifdef OBSERVE_RC
void *observed_alloc(size_t size) {
    record(&allocation, (uintptr_t)__builtin_frame_address(0));
    return malloc(size);
}

void observed_free(void *p) {
    if (p) record(&release, (uintptr_t)__builtin_frame_address(0));
    free(p);
}
#endif

static int exercise(int32_t n) {
    allocation = traversal = release = (Range){0};
    if (ed_traverse(n) != n + 1 || traversal.calls != (size_t)n) return 0;
#ifdef OBSERVE_RC
    if (allocation.calls != (size_t)n || release.calls != (size_t)n) return 0;
#endif
    return 1;
}

static uintptr_t span(Range r) {
    return r.high - r.low;
}

int32_t check_stack(void) {
    if (!exercise(1024)) return 0;
    Range build = allocation, walk = traversal, drop = release;
    return exercise(1000000) && span(allocation) <= span(build) &&
           span(traversal) <= span(walk) && span(release) <= span(drop);
}
