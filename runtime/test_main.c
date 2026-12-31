#include <stdint.h>
#include <stdlib.h>

extern void sc_test(int64_t index);

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    char *end;
    long long index = strtoll(argv[1], &end, 10);
    if (end == argv[1] || *end || index < 0) return 2;
    sc_test(index);
    return 0;
}
