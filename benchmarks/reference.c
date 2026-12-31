#define _POSIX_C_SOURCE 200809L
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static uint64_t now(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts)) abort();
    return UINT64_C(1000000000) * ts.tv_sec + ts.tv_nsec;
}

static double ir_addon(const double (*row)[3], size_t n) {
    double total = 0;
    for (size_t i = 0; i < n; ++i) {
        double a = row[i][0], b = row[i][1], c = row[i][2];
        total += 0.005 * sqrt(a*a + b*b + c*c + 1.4*a*b + 1.4*b*c + 0.6*a*c);
    }
    return total;
}

int main(int argc, char **argv) {
    if (argc != 5) return 1;
    const size_t currencies = 16;
    if (strtoul(argv[1], NULL, 10) != currencies) return 1;
    const size_t runs = strtoul(argv[2], NULL, 10);
    const size_t loops = strtoul(argv[3], NULL, 10);
    const size_t n = strtoul(argv[4], NULL, 10);
    double (*rows)[3] = calloc(n * currencies, sizeof *rows);
    double *out = calloc(n, sizeof *out);
    if (!rows || !out || fread(rows, sizeof *rows, n * currencies, stdin) != n * currencies)
        return 1;
    for (size_t run = 0; run < runs + 2; ++run) {
        uint64_t t = now();
        for (size_t k = 0; k < loops; ++k) {
            __asm__ volatile("" : : "r"(rows) : "memory");
            for (size_t i = 0; i < n; ++i)
                out[i] = ir_addon(rows + i * currencies, currencies);
            __asm__ volatile("" : : "r"(out) : "memory");
        }
        if (run >= 2) fprintf(stderr, "%llu\n", (unsigned long long)(now() - t));
    }
    int ok = fwrite(out, sizeof *out, n, stdout) == n;
    free(out);
    free(rows);
    return !ok;
}
