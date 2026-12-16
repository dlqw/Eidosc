#include <stdint.h>
#include <stdio.h>
#include <string.h>
extern int32_t ed_fifo(int32_t n);
extern int64_t sampleticks(void);
int main(int argc, char **argv) {
    if (argc != 3) return 2;
    if (strcmp(argv[1], "queue") || strcmp(argv[2], "131072")) return 2;
    int64_t start = sampleticks();
    int32_t sum = ed_fifo(131072);
    int64_t stop = sampleticks();
    printf("%d\n%lld\n", sum, (long long)(stop - start));
    return 0;
}
