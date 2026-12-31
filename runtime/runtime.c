// Scythe's host runtime. No values here outlive their statically owned data.
#include <ctype.h>
#include <float.h>
#include <inttypes.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <fcntl.h>
#include <io.h>

// Keep redirected output byte-for-byte identical across hosts. Windows
// consoles still get the CRT's normal cursor handling for interactive play.
__attribute__((constructor)) static void configure_streams(void) {
    int out = _fileno(stdout), err = _fileno(stderr);
    if (out >= 0 && !_isatty(out)) _setmode(out, _O_BINARY);
    if (err >= 0 && !_isatty(err)) _setmode(err, _O_BINARY);
}
#endif

static _Noreturn void fail(const char *message, int64_t line) {
    fflush(stdout);
    if (line > 0)
        fprintf(stderr, "runtime error on line %" PRId64 ": %s\n", line, message);
    else
        fprintf(stderr, "runtime error: %s\n", message);
    exit(1);
}

void sc_print_str(const char *s) { puts(s); }
void sc_print_int(int64_t n) { printf("%" PRId64 "\n", n); }
// The sign of a NaN can vary between a folded constant and a native operation.
static void print_float(double n, int digits) {
    if (isnan(n)) puts("nan");
    else printf("%.*g\n", digits, n);
}
void sc_print_f32(float n) { print_float(n, FLT_DECIMAL_DIG); }
void sc_print_f64(double n) { print_float(n, DBL_DECIMAL_DIG); }
void sc_print_bool(int64_t b) { puts(b ? "true" : "false"); }
int64_t sc_equal(const char *a, const char *b) { return strcmp(a, b) == 0; }

void sc_assert(int64_t b, int64_t line) {
    if (!b) fail("assertion failed", line);
}

_Noreturn void sc_overflow(int64_t line) { fail("integer overflow", line); }

_Noreturn void sc_invalid_int(int64_t line) {
    fail("cannot convert a non-finite or out-of-range float to int", line);
}

// LLVM checks both invalid operand pairs before emitting sdiv or srem.
int64_t sc_div(int64_t a, int64_t b, int64_t line) {
    if (!b) fail("division by zero", line);
    if (a == INT64_MIN && b == -1) sc_overflow(line);
    return a / b;
}

int64_t sc_rem(int64_t a, int64_t b, int64_t line) {
    if (!b) fail("remainder by zero", line);
    if (a == INT64_MIN && b == -1) sc_overflow(line);
    return a % b;
}

int64_t sc_read_int(void) {
    fflush(stdout);
    int c;
    do {
        c = getchar();
    } while (isspace(c));
    if (c == EOF) fail("expected an integer but input ended", 0);
    int negative = c == '-';
    if (negative || c == '+') c = getchar();
    if (!isdigit(c)) fail("expected a decimal integer", 0);

    uint64_t n = 0;
    uint64_t limit = (uint64_t)INT64_MAX + negative;
    do {
        unsigned digit = (unsigned)(c - '0');
        if (n > (limit - digit) / 10) fail("integer input is out of range", 0);
        n = n * 10 + digit;
        c = getchar();
    } while (isdigit(c));
    if (c != EOF && !isspace(c)) fail("unexpected character after integer", 0);
    if (negative && n == limit) return INT64_MIN;
    return negative ? -(int64_t)n : (int64_t)n;
}

double sc_read_float(void) {
    fflush(stdout);
    int c;
    do {
        c = getchar();
    } while (isspace(c));
    if (c == EOF) fail("expected a float but input ended", 0);

    // Keep strtod's correctly rounded conversion but reject its extra forms
    // (hex, NaN, infinity) and partial matches. The host starts in the C locale.
    char token[256];
    size_t count = 0;
    int exponent = 0, nonzero = 0;
    do {
        if (count == sizeof token - 1) fail("float input exceeds 255 bytes", 0);
        if (c == 'e' || c == 'E') {
            exponent = 1;
        } else if (isdigit(c)) {
            if (!exponent && c != '0') nonzero = 1;
        } else if (c != '+' && c != '-' && c != '.') {
            fail("expected a decimal float", 0);
        }
        token[count++] = (char)c;
        c = getchar();
    } while (c != EOF && !isspace(c));
    token[count] = '\0';
    char *end;
    double value = strtod(token, &end);
    if (end != token + count) fail("expected a decimal float", 0);
    // Nonzero subnormals are valid, even when strtod also sets ERANGE.
    if (!isfinite(value) || (nonzero && value == 0.0))
        fail("float input is out of range", 0);
    return value;
}

// A game-only SplitMix64 stream. Reject the incomplete interval before %.
int64_t sc_random(int64_t upper) {
    if (upper <= 0) fail("random requires a positive upper bound", 0);
    static uint64_t state;
    static int initialized;
    if (!initialized) {
#ifdef _WIN32
        // Mix a high-resolution clock and process ID so simultaneous runs
        // do not repeat a sequence from a low-resolution wall clock.
        LARGE_INTEGER counter;
        QueryPerformanceCounter(&counter);
        state = (uint64_t)counter.QuadPart ^ ((uint64_t)GetCurrentProcessId() << 32);
#else
        struct timespec ts = {0};
        timespec_get(&ts, TIME_UTC);
        state = (uint64_t)ts.tv_sec ^ ((uint64_t)ts.tv_nsec << 32);
#endif
        initialized = 1;
    }
    const uint64_t bound = (uint64_t)upper;
    uint64_t x;
    do {
        state += UINT64_C(0x9e3779b97f4a7c15);
        x = state;
        x = (x ^ (x >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)) * UINT64_C(0x94d049bb133111eb);
        x ^= x >> 31;
    } while (x < -bound % bound);
    return (int64_t)(x % bound);
}
