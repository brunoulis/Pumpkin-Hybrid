/* Double.toString and Float.toString as the JDK writes them (JDK 19+): the shortest decimal
 * that rounds to the value, the closest of those, and when one digit is enough, the closest
 * decimal of one or two digits. The C library rounds printf correctly, so trying 1, 2, ...
 * significant digits with "%.*e" until strtod reads the value back finds that decimal. */

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int put(uint16_t *out, int at, const char *text) {
    for (; *text; text++) out[at++] = (uint16_t)*text;
    return at;
}

static int reads_back(const char *text, double value, int is_float) {
    return is_float ? strtof(text, NULL) == (float)value : strtod(text, NULL) == value;
}

/* The decimal of `count` digits one unit away from `digits` (up or down), in "%e" form. */
static void neighbour(const char *digits, int count, int exponent, int up, char *text) {
    char next[24];
    memcpy(next, digits, (size_t)count);
    int i = count - 1;
    if (up) {
        while (i >= 0 && next[i] == '9') next[i--] = '0';
        if (i < 0) {
            next[0] = '1';
            exponent++;
        } else {
            next[i]++;
        }
    } else {
        while (i >= 0 && next[i] == '0') next[i--] = '9';
        next[i]--;
        if (next[0] == '0') {
            memset(next, '9', (size_t)count);
            exponent--;
        }
    }
    int at = 0;
    text[at++] = next[0];
    text[at++] = '.';
    for (int k = 1; k < count; k++) text[at++] = next[k];
    snprintf(text + at, 16, "e%d", exponent);
}

/* The closest decimal of `count` digits that reads back as value, if there is one. Next to a
 * power of two the interval below is half the one above, so the closest candidate may miss
 * while its upper neighbour reads back. */
static int closest(double value, int is_float, int count, char *best) {
    char candidates[3][40];
    snprintf(candidates[0], 40, "%.*e", count - 1, value);
    char digits[24];
    int found = 0;
    char *mark = strchr(candidates[0], 'e');
    int exponent = atoi(mark + 1);
    for (char *c = candidates[0]; c < mark; c++) {
        if (*c >= '0' && *c <= '9') digits[found++] = *c;
    }
    neighbour(digits, count, exponent, 1, candidates[1]);
    neighbour(digits, count, exponent, 0, candidates[2]);
    long double target = (long double)value;
    int chosen = -1;
    long double distance = 0;
    for (int k = 0; k < 3; k++) {
        if (!reads_back(candidates[k], value, is_float)) continue;
        long double away = fabsl(strtold(candidates[k], NULL) - target);
        if (chosen < 0 || away < distance) {
            chosen = k;
            distance = away;
        }
    }
    if (chosen < 0) return 0;
    strcpy(best, candidates[chosen]);
    return 1;
}

/* Significant digits (no point, no trailing zeros) and the decimal exponent of value. */
static void shortest(double value, int is_float, char *digits, int *exponent) {
    char text[40];
    int count = 1;
    while (count < 17 && !closest(value, is_float, count, text)) count++;
    if (count == 17) closest(value, is_float, 17, text);
    /* One digit reads back: the closest decimal of one or two digits has two at most. */
    if (count == 1) {
        char two[40];
        if (closest(value, is_float, 2, two)) memcpy(text, two, sizeof two);
    }
    char *mark = strchr(text, 'e');
    *exponent = atoi(mark + 1);
    int length = 0;
    for (char *c = text; c < mark; c++) {
        if (*c >= '0' && *c <= '9') digits[length++] = *c;
    }
    while (length > 1 && digits[length - 1] == '0') length--;
    digits[length] = 0;
}

static int format(double value, int is_float, uint16_t *out) {
    if (isnan(value)) return put(out, 0, "NaN");
    if (isinf(value)) return put(out, 0, value > 0 ? "Infinity" : "-Infinity");
    if (value == 0) return put(out, 0, signbit(value) ? "-0.0" : "0.0");
    int at = 0;
    if (value < 0) {
        at = put(out, at, "-");
        value = -value;
    }
    char digits[24];
    int exponent;
    shortest(value, is_float, digits, &exponent);
    int count = (int)strlen(digits);
    if (exponent >= -3 && exponent < 7) {
        if (exponent < 0) {
            at = put(out, at, "0.");
            for (int i = 0; i < -exponent - 1; i++) out[at++] = '0';
            at = put(out, at, digits);
        } else {
            for (int i = 0; i <= exponent; i++) out[at++] = i < count ? (uint16_t)digits[i] : '0';
            out[at++] = '.';
            if (count > exponent + 1) {
                at = put(out, at, digits + exponent + 1);
            } else {
                out[at++] = '0';
            }
        }
        return at;
    }
    out[at++] = (uint16_t)digits[0];
    out[at++] = '.';
    at = put(out, at, count > 1 ? digits + 1 : "0");
    char power[8];
    snprintf(power, sizeof power, "E%d", exponent);
    return put(out, at, power);
}

/* Writes the units into out, which holds at least 32, and returns how many. */
int pumpkin_java_double_to_string(double value, uint16_t *out) {
    return format(value, 0, out);
}

int pumpkin_java_float_to_string(float value, uint16_t *out) {
    return format((double)value, 1, out);
}
