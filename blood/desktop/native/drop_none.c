// The picker and the clipboard remain available on hosts without a drop adapter.
#include <stdint.h>
#include <stddef.h>

uint64_t gnsscope_drop_poll(uint64_t mode, uint8_t *out, size_t capacity) {
    (void)mode;
    (void)out;
    (void)capacity;
    return 0;
}
