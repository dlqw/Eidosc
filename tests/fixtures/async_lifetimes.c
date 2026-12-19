/* Only the test program calls these wrappers. The runtime is unchanged.
 * A double free and a leak can cancel in a simple allocation counter. */
typedef __SIZE_TYPE__ size;
extern void *eidos_host_alloc(size);
extern void *eidos_host_realloc(void *, size);
extern void eidos_host_free(void *);
extern void *eidos_launch(void *, void *);
extern void eidos_join(void *);
extern int checked_main(int, void *);

static unsigned lock, error, launches, joins, allocations, releases;
static void *memory[4096], *workers[128];

static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE)) {}
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }

static int change(void **slots, unsigned n, void *p, int add) {
    unsigned vacant = n;
    for (unsigned i = 0; i < n; i++) {
        if (slots[i] == p) {
            if (add) return 0;
            slots[i] = 0;
            return 1;
        }
        if (!slots[i]) vacant = i;
    }
    if (!add || vacant == n) return 0;
    slots[vacant] = p;
    return 1;
}

void *checked_alloc(size n) {
    void *p = eidos_host_alloc(n);
    if (p) {
        enter();
        if (!change(memory, 4096, p, 1)) error = 71;
        allocations++;
        leave();
    }
    return p;
}
void checked_free(void *p) {
    if (!p) return;
    enter();
    int live = change(memory, 4096, p, 0);
    if (!live) error = 72;
    releases++;
    leave();
    if (live) eidos_host_free(p);
}
void *checked_realloc(void *old, size n) {
    if (!old) return checked_alloc(n);
    enter();
    if (!change(memory, 4096, old, 0)) {
        error = 73;
        leave();
        return 0;
    }
    void *p = eidos_host_realloc(old, n);
    if (!change(memory, 4096, p ? p : old, 1)) error = 74;
    leave();
    return p;
}
void *checked_launch(void *worker, void *context) {
    void *p = eidos_launch(worker, context);
    enter();
    if (!p || !change(workers, 128, p, 1)) error = 75;
    launches++;
    leave();
    return p;
}
void checked_join(void *p) {
    enter();
    int live = p && change(workers, 128, p, 0);
    if (!live) error = 76;
    leave();
    if (live) eidos_join(p);
    enter();
    joins++;
    leave();
}
int eidos_main(int argc, void *argv) {
    int status = checked_main(argc, argv);
    enter();
    if (error) status = error;
    else if (launches != EXPECTED || joins != launches) status = 77;
    else if (!allocations || allocations != releases) status = 78;
    leave();
    return status;
}
