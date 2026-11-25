#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
int pumpkin_java_double_to_string(double, uint16_t *);
int pumpkin_java_float_to_string(float, uint16_t *);
int main(void) {
    char line[256]; long bad = 0, total = 0;
    while (fgets(line, sizeof line, stdin)) {
        char *hex = strtok(line, "\t"), *jd = strtok(NULL, "\t"), *jf = strtok(NULL, "\n");
        uint64_t b = strtoull(hex, NULL, 16); double d; memcpy(&d, &b, 8);
        uint16_t u[64]; char s[64]; int n = pumpkin_java_double_to_string(d, u);
        for (int i = 0; i < n; i++) s[i] = (char)u[i];
        s[n] = 0;
        n = pumpkin_java_float_to_string((float)d, u); char t[64];
        for (int i = 0; i < n; i++) t[i] = (char)u[i];
        t[n] = 0;
        total++;
        if (strcmp(s, jd) || strcmp(t, jf)) { if (bad++ < 12) printf("DIFF %s java=%s c=%s | float java=%s c=%s\n", hex, jd, s, jf, t); }
    }
    printf("checked %ld, differing %ld\n", total, bad);
    return 0;
}
