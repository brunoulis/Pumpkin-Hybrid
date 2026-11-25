#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
double pumpkin_fdlibm_asin(double);
double pumpkin_fdlibm_acos(double);
double pumpkin_fdlibm_atan(double);
int main(void) {
    char line[256];
    long total[3] = {0}, bad[3] = {0};
    const char *names[3] = {"asin", "acos", "atan"};
    while (fgets(line, sizeof line, stdin)) {
        char *f = strtok(line, "\t"), *xs = strtok(NULL, "\t"), *ys = strtok(NULL, "\t"), *jm = strtok(NULL, "\t"), *js = strtok(NULL, "\n");
        (void)ys;
        int k = strcmp(f, "asin") == 0 ? 0 : strcmp(f, "acos") == 0 ? 1 : strcmp(f, "atan") == 0 ? 2 : -1;
        if (k < 0) continue;
        uint64_t b = strtoull(xs, NULL, 16); double x; memcpy(&x, &b, 8);
        double r = k == 0 ? pumpkin_fdlibm_asin(x) : k == 1 ? pumpkin_fdlibm_acos(x) : pumpkin_fdlibm_atan(x);
        uint64_t rb; memcpy(&rb, &r, 8);
        for (int c = 0; c < 2; c++) {
            uint64_t jb = strtoull(c == 0 ? jm : js, NULL, 16); double j; memcpy(&j, &jb, 8);
            total[k]++;
            if (!(jb == rb || (isnan(j) && isnan(r)))) bad[k]++;
        }
    }
    for (int k = 0; k < 3; k++) printf("%s: %ld differing of %ld (Math and StrictMath)\n", names[k], bad[k], total[k]);
    return 0;
}
