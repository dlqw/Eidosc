#include "../../runtime/eidos_host.h"
#include <stdlib.h>

extern int32_t ed_total(int32_t);
extern int32_t ed_quotient(int32_t, int32_t);
extern int32_t ed_mapped(int32_t);
extern int32_t ed_logValue(int32_t);

static int live, resizes, printed;
static char mode;

void *eidos_host_alloc(size_t size) {
    if (mode == 'a') return NULL;
    void *p = malloc(size);
    if (p) ++live;
    return p;
}
void eidos_host_free(void *p) {
    if (!p || !live) exit(78);
    --live;
    free(p);
}
void *eidos_host_realloc(void *p, size_t size) {
    ++resizes;
    if (mode == 'r') return NULL;
    return realloc(p, size);
}
_Noreturn void eidos_host_abort(void) {
    exit(73);
}
int32_t eidos_host_putchar(int32_t byte) {
    static const char expected[] = "42\n";
    if (printed >= 3 || byte != expected[printed++]) exit(74);
    return byte;
}

int main(int argc, char **argv) {
    mode = argc > 1 ? argv[1][0] : 0;
    if (mode == 'z') return ed_quotient(1, 0);
    if (mode == 'o') return ed_quotient(INT32_MIN, -1);
    if (ed_total(40) != 42 || !resizes || live) return 75;
    if (ed_mapped(40) != 42 || live) return 79;
    if (ed_quotient(84, 2) != 42) return 76;
    if (ed_logValue(42) != 42 || printed != 3) return 77;
    return 0;
}
