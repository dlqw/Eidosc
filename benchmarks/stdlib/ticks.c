#include <stdint.h>

#ifdef _WIN32
#include <windows.h>
int64_t sampleticks(void) {
    LARGE_INTEGER now, freq;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&now);
    return (now.QuadPart / freq.QuadPart) * 1000000 +
           (now.QuadPart % freq.QuadPart) * 1000000 / freq.QuadPart;
}
#else
#include <time.h>
int64_t sampleticks(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (int64_t)now.tv_sec * 1000000 + now.tv_nsec / 1000;
}
#endif
