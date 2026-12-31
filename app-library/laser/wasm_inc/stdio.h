#pragma once
#include <stddef.h>
static inline int printf(const char *f, ...) { (void)f; return 0; }
static inline int snprintf(char *s, size_t n, const char *f, ...) { (void)s; (void)n; (void)f; return 0; }
static inline int putchar(int c) { return c; }
