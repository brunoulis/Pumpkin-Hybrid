#include <stdio.h>
#include <string.h>
#include <stdint.h>
double pumpkin_hotspot_sin(double), pumpkin_hotspot_cos(double), pumpkin_hotspot_tan(double),
    pumpkin_hotspot_exp(double), pumpkin_hotspot_log(double), pumpkin_hotspot_log10(double),
    pumpkin_hotspot_pow(double, double), pumpkin_hotspot_cbrt(double), pumpkin_hotspot_tanh(double);
static uint64_t bits(double d) { uint64_t b; memcpy(&b, &d, 8); return b; }
int main(int argc, char **argv) {
    FILE *f = fopen(argv[1], "r");
    unsigned long long a, b;
    while (fscanf(f, "%llx %llx", &a, &b) == 2) {
        double x, y; memcpy(&x, &a, 8); memcpy(&y, &b, 8);
        double r[] = { pumpkin_hotspot_sin(x), pumpkin_hotspot_cos(x), pumpkin_hotspot_tan(x),
            pumpkin_hotspot_exp(x), pumpkin_hotspot_log(x), pumpkin_hotspot_log10(x),
            pumpkin_hotspot_pow(x, y), pumpkin_hotspot_cbrt(x), pumpkin_hotspot_tanh(x) };
        for (int i = 0; i < 9; i++) printf("%llx ", (unsigned long long) bits(r[i]));
        printf("\n");
    }
}
