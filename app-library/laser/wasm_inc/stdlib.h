#pragma once
#include <stddef.h>
#include <stdint.h>
void *malloc(size_t);
void *calloc(size_t, size_t);
void *realloc(void *, size_t);
void free(void *);
_Noreturn void abort(void);
static inline float strtof(const char *s, char **e) { (void)s; (void)e; return 0.0f; }
static inline double strtod(const char *s, char **e) { (void)s; (void)e; return 0.0; }
