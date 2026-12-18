#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>

typedef struct { uint8_t x, y, z; } Triple;
typedef struct { float x, y; } Pair;
typedef struct { Pair start; int32_t label; } Mixed;
typedef struct { double x, y, z; } ThreeD;
typedef struct { Mixed place; ThreeD vector; Triple rgb; } Record;

_Static_assert(sizeof(Mixed) == 12 && offsetof(Mixed, label) == 8, "Mixed layout");
_Static_assert(_Alignof(Record) == 8 && offsetof(Record, vector) == 16 &&
               offsetof(Record, rgb) == 40 && sizeof(Record) == 48, "Record layout");

extern Mixed ed_spill(int32_t, int32_t, int32_t, int32_t, int32_t, int32_t, Mixed, Pair, int32_t);
extern Mixed ed_checkSpill(Mixed);

Mixed round_spill(int32_t a, int32_t b, int32_t c, int32_t d, int32_t e,
                  int32_t f, Mixed m, Pair extra, int32_t k) {
    if (a != 1 || b != 2 || c != 3 || d != 4 || e != 5 || f != 6 || k != 7)
        return (Mixed){{0, 0}, -1};
    return ed_spill(a,b,c,d,e,f,m,extra,k);
}

extern Triple ed_cycle(Triple);
extern Mixed ed_pair(Mixed);
extern ThreeD ed_reverse(ThreeD);
extern Record ed_adjust(Record);
extern bool ed_flip(bool);
extern int8_t ed_next(int8_t);

Record original(void) {
    return (Record){{{1.25f, 2.5f}, 42}, {1.0, 2.0, 3.0}, {1, 2, 3}};
}
typedef struct { Triple color; Record first; Mixed point; Record last; } Batch;
_Static_assert(offsetof(Batch, first) == 8 && offsetof(Batch, last) == 72 &&
               sizeof(Batch) == 120, "nested ABI layout");
extern Batch ed_reorder(Batch);
Batch reorder_batch(Batch x) {
    x.last.vector.y += x.first.vector.x;
    return x;
}
typedef struct Object Object;
typedef int32_t (*Method)(Object *, const Triple *, int32_t);
struct Object { Method *methods; int32_t bias; };
static int32_t twice(int32_t n) { return n * 2; }
static int32_t combine(Object *self, const Triple *v, int32_t n) {
    return self->bias + v->x + v->y + v->z + n;
}
extern int32_t ed_invoke(uintptr_t, uintptr_t);
int32_t verify(Record changed) {
    Method table[] = { NULL, combine };
    Object object = { table, 22 };
    if (ed_invoke((uintptr_t)twice, (uintptr_t)&object) != 42) return 0;
    Batch b = ed_reorder((Batch){{4,5,6}, original(), changed.place, changed});
    if (b.color.x != 5 || b.first.vector.x != 3.0 || b.last.vector.y != 5.0 ||
        b.point.start.x != 1.25f || b.last.rgb.z != 3) return 0;
    Record v = ed_adjust(changed);
    Triple rgb = ed_cycle(v.rgb);
    Mixed m = ed_pair(v.place);
    Mixed spilled = ed_checkSpill(m);
    ThreeD d = ed_reverse(v.vector);
    return spilled.label == 70 && spilled.start.x == 2.75f && spilled.start.y == 1.75f &&
           rgb.x == 1 && rgb.y == 2 && rgb.z == 3 &&
           m.start.x == 2.5f && m.start.y == 1.25f && m.label == 42 &&
           d.x == 3.0 && d.y == 2.0 && d.z == 1.0 &&
           ed_next(-2) == -1 && !ed_flip(true) && ed_flip(false);
}
