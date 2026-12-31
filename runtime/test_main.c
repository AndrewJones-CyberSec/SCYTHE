#include <stdint.h>
#include <stdlib.h>

#ifdef SCYTHE_COVERAGE
#include <inttypes.h>
#include <stdio.h>

// The runner starts a fresh process for each test. The mask records whether
// each edited expression executed, even if it ran many times in a loop.
static uint64_t hits;

void sc_hit(int64_t index) {
    if (index < 0 || index >= 64) exit(2);
    hits |= UINT64_C(1) << index;
}
#endif

extern void sc_test(int64_t index);

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    char *end;
    long long index = strtoll(argv[1], &end, 10);
    if (end == argv[1] || *end || index < 0) return 2;
    sc_test(index);
#ifdef SCYTHE_COVERAGE
    fprintf(stderr, "SCYTHE-COVERAGE:%" PRIu64 "\n", hits);
#endif
    return 0;
}
