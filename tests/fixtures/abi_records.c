#include <stdint.h>
#include <stdbool.h>

typedef struct { uint8_t x, y, z; } Triple;
typedef struct { float x, y; } Pair;
typedef struct { Pair start; int32_t label; } Mixed;
typedef struct { double x, y, z; } ThreeD;
typedef struct { Mixed place; ThreeD vector; Triple rgb; } Record;

extern Triple ed_cycle(Triple);
extern Mixed ed_pair(Mixed);
extern ThreeD ed_reverse(ThreeD);
extern Record ed_adjust(Record);
extern bool ed_flip(bool);
extern int8_t ed_next(int8_t);

Record original(void) {
    return (Record){{{1.25f, 2.5f}, 42}, {1.0, 2.0, 3.0}, {1, 2, 3}};
}
int32_t verify(Record changed) {
    Record v = ed_adjust(changed);
    Triple rgb = ed_cycle(v.rgb);
    Mixed m = ed_pair(v.place);
    ThreeD d = ed_reverse(v.vector);
    return rgb.x == 1 && rgb.y == 2 && rgb.z == 3 &&
           m.start.x == 2.5f && m.start.y == 1.25f && m.label == 42 &&
           d.x == 3.0 && d.y == 2.0 && d.z == 1.0 &&
           ed_next(-2) == -1 && !ed_flip(true) && ed_flip(false);
}
