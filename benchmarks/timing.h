#pragma once
#ifdef _WIN32
#define _CRT_SECURE_NO_WARNINGS
#else
#define _POSIX_C_SOURCE 200809L
#endif
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <time.h>
#endif
#ifdef _WIN32
static uint64_t now(void) {
    LARGE_INTEGER counter;
    if (!QueryPerformanceCounter(&counter)) abort();
    return (uint64_t)counter.QuadPart;
}
static uint64_t frequency(void) {
    LARGE_INTEGER rate;
    if (!QueryPerformanceFrequency(&rate)) abort();
    return (uint64_t)rate.QuadPart;
}
#else
static uint64_t now(void) {
    struct timespec time;
    if (clock_gettime(CLOCK_MONOTONIC, &time)) abort();
    return (uint64_t)time.tv_sec * 1000000000 + time.tv_nsec;
}
static uint64_t frequency(void) { return 1000000000; }
#endif

static int parse_parameter(const char *s) {
    if (!s) abort();
    char *end = NULL;
    long n = strtol(s, &end, 10);
    if (!*s || *end || n < 0 || n > 100000000) abort();
    return (int)n;
}

static int parameter(const char *name) {
    return parse_parameter(getenv(name));
}
