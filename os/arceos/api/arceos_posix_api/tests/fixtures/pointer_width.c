#include <stdint.h>
#include <setjmp.h>

_Static_assert(sizeof(intptr_t) == sizeof(void *), "intptr_t must hold a pointer");
_Static_assert(sizeof(uintptr_t) == sizeof(void *), "uintptr_t must hold a pointer");
_Static_assert(INTPTR_MAX == __INTPTR_MAX__, "signed pointer limit must match the target ABI");
_Static_assert(INTPTR_MIN == -__INTPTR_MAX__ - 1, "signed pointer minimum must match the target ABI");
_Static_assert(UINTPTR_MAX == __UINTPTR_MAX__, "unsigned pointer limit must match the target ABI");
_Static_assert(SIZE_MAX == __SIZE_MAX__, "object size limit must match the target ABI");

#if defined(__arm__)
/* musl ARM EABI public storage contract; no non-local jump is executed here. */
_Static_assert(sizeof(__jmp_buf) == 256, "ARM jump storage must reserve 256 bytes");
_Static_assert(_Alignof(__jmp_buf) == 8, "ARM jump storage requires 8-byte alignment");
_Static_assert(_Alignof(jmp_buf) == 8, "jmp_buf must preserve ARM jump alignment");
_Static_assert(sizeof(jmp_buf) == 392, "ARM signal-mask storage must retain its ABI layout");
#endif
