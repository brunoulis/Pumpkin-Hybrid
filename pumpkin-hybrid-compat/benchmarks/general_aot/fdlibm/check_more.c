#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
double pumpkin_fdlibm_log(double), pumpkin_fdlibm_exp(double), pumpkin_fdlibm_expm1(double), pumpkin_fdlibm_log1p(double), pumpkin_fdlibm_sinh(double), pumpkin_fdlibm_cosh(double), pumpkin_fdlibm_hypot(double,double), pumpkin_fdlibm_atan2(double,double);
static const char *names[] = {"log","exp","expm1","log1p","sinh","cosh","hypot","atan2"};
int main(void) {
    char line[256]; long total[8][2] = {{0}}, bad[8][2] = {{0}};
    while (fgets(line, sizeof line, stdin)) {
        char *f = strtok(line, "\t"), *xs = strtok(NULL, "\t"), *ys = strtok(NULL, "\t"), *jm = strtok(NULL, "\t"), *js = strtok(NULL, "\n");
        int k = -1; for (int i = 0; i < 8; i++) if (!strcmp(f, names[i])) k = i;
        if (k < 0) continue;
        uint64_t b = strtoull(xs, NULL, 16), c = strtoull(ys, NULL, 16); double x, y; memcpy(&x, &b, 8); memcpy(&y, &c, 8);
        double r = k==0?pumpkin_fdlibm_log(x):k==1?pumpkin_fdlibm_exp(x):k==2?pumpkin_fdlibm_expm1(x):k==3?pumpkin_fdlibm_log1p(x):k==4?pumpkin_fdlibm_sinh(x):k==5?pumpkin_fdlibm_cosh(x):k==6?pumpkin_fdlibm_hypot(x,y):pumpkin_fdlibm_atan2(x,y);
        uint64_t rb; memcpy(&rb, &r, 8);
        for (int s = 0; s < 2; s++) { uint64_t jb = strtoull(s == 0 ? jm : js, NULL, 16); double j; memcpy(&j, &jb, 8); total[k][s]++; if (!(jb == rb || (isnan(j) && isnan(r)))) bad[k][s]++; }
    }
    for (int k = 0; k < 8; k++) printf("%s: Math %ld/%ld differ, StrictMath %ld/%ld differ\n", names[k], bad[k][0], total[k][0], bad[k][1], total[k][1]);
}
