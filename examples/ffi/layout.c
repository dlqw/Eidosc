#include <stdint.h>
#include <stddef.h>

typedef struct { uint32_t width, height; } Size;

_Static_assert(sizeof(Size) == 8, "Size ABI");
_Static_assert(_Alignof(Size) == _Alignof(uint32_t), "Size alignment");
_Static_assert(offsetof(Size, height) == 4, "Size fields");

extern Size ed_transpose(Size value);

Size device_size(uint32_t id) {
    return ed_transpose((Size){42, id});
}
