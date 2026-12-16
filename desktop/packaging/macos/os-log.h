/* The single public-string os_log_with_type call in NSH 0.9.0's os_log.c.
 * Clang emits the unified logging record and the format in __oslogstring. */
#pragma once
#include <stdint.h>
typedef struct os_log_s *os_log_t;
typedef uint8_t os_log_type_t;
extern const char __dso_handle;
extern _Bool os_log_type_enabled(os_log_t, os_log_type_t);
extern void _os_log_impl(const void *, os_log_t, os_log_type_t, const char *, uint8_t *, uint32_t);

#define os_log_with_type(logger,kind,fmt,arg) do { \
    if (os_log_type_enabled(logger,kind)) { \
        static const char format[] __attribute__((section("__TEXT,__oslogstring,cstring_literals"),used)) = fmt; \
        uint8_t buf[__builtin_os_log_format_buffer_size(fmt,arg)]; \
        __builtin_os_log_format(buf,fmt,arg); \
        _os_log_impl(&__dso_handle,logger,kind,format,buf,sizeof buf); \
    } \
} while (0)
