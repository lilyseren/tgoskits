#include <stdint.h>

_Static_assert(sizeof(intptr_t) == sizeof(void *), "intptr_t must hold a pointer");
_Static_assert(sizeof(uintptr_t) == sizeof(void *), "uintptr_t must hold a pointer");
_Static_assert(INTPTR_MAX == __INTPTR_MAX__, "signed pointer limit must match the target ABI");
_Static_assert(INTPTR_MIN == -__INTPTR_MAX__ - 1, "signed pointer minimum must match the target ABI");
_Static_assert(UINTPTR_MAX == __UINTPTR_MAX__, "unsigned pointer limit must match the target ABI");
_Static_assert(SIZE_MAX == __SIZE_MAX__, "object size limit must match the target ABI");
