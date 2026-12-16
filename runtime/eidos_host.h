#ifndef EIDOS_HOST_H
#define EIDOS_HOST_H
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Return exclusive storage aligned to at least 16 bytes or null. Allocation
   sizes include the Eidos header. A failed resize keeps the old block live. */
void *eidos_host_alloc(size_t bytes);
void *eidos_host_realloc(void *block, size_t bytes);
void eidos_host_free(void *block);

/* The argument is an unsigned byte, promoted to int32_t. */
int32_t eidos_host_putchar(int32_t byte);

#ifdef __cplusplus
[[noreturn]] void eidos_host_abort(void);
}
#else
_Noreturn void eidos_host_abort(void);
#endif

#endif
