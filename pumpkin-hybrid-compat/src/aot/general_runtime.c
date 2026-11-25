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

/* asin, acos and atan, the same as Java's StrictMath and Math, which run fdlibm 5.3. Ported
 * from the Rust libm crate (MIT), from musl and FreeBSD msun:
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunSoft, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */

static uint32_t high_word(double x) {
    uint64_t bits;
    memcpy(&bits, &x, 8);
    return (uint32_t)(bits >> 32);
}

static uint32_t low_word(double x) {
    uint64_t bits;
    memcpy(&bits, &x, 8);
    return (uint32_t)bits;
}

static double from_bits(uint64_t bits) {
    double x;
    memcpy(&x, &bits, 8);
    return x;
}

static double without_low_word(double x) {
    uint64_t bits;
    memcpy(&bits, &x, 8);
    return from_bits(bits & 0xffffffff00000000ULL);
}

static const double PIO2_HI = 1.57079632679489655800e+00;
static const double PIO2_LO = 6.12323399573676603587e-17;
static const double PS0 = 1.66666666666666657415e-01;
static const double PS1 = -3.25565818622400915405e-01;
static const double PS2 = 2.01212532134862925881e-01;
static const double PS3 = -4.00555345006794114027e-02;
static const double PS4 = 7.91534994289814532176e-04;
static const double PS5 = 3.47933107596021167570e-05;
static const double QS1 = -2.40339491173441421878e+00;
static const double QS2 = 2.02094576023350569471e+00;
static const double QS3 = -6.88283971605453293030e-01;
static const double QS4 = 7.70381505559019352791e-02;

static double rational(double z) {
    double p = z * (PS0 + z * (PS1 + z * (PS2 + z * (PS3 + z * (PS4 + z * PS5)))));
    double q = 1.0 + z * (QS1 + z * (QS2 + z * (QS3 + z * QS4)));
    return p / q;
}

double pumpkin_fdlibm_asin(double x) {
    uint32_t hx = high_word(x);
    uint32_t ix = hx & 0x7fffffff;
    if (ix >= 0x3ff00000) {
        uint32_t lx = low_word(x);
        if (((ix - 0x3ff00000) | lx) == 0) return x * PIO2_HI + from_bits(0x3870000000000000ULL);
        return 0.0 / (x - x);
    }
    if (ix < 0x3fe00000) {
        if (ix >= 0x00100000 && ix < 0x3e500000) return x;
        return x + x * rational(x * x);
    }
    double z = (1.0 - fabs(x)) * 0.5;
    double s = sqrt(z);
    double r = rational(z);
    if (ix >= 0x3fef3333) {
        x = PIO2_HI - (2. * (s + s * r) - PIO2_LO);
    } else {
        double f = without_low_word(s);
        double c = (z - f * f) / (s + f);
        x = 0.5 * PIO2_HI - (2.0 * s * r - (PIO2_LO - 2.0 * c) - (0.5 * PIO2_HI - 2.0 * f));
    }
    return (hx >> 31) != 0 ? -x : x;
}

double pumpkin_fdlibm_acos(double x) {
    double tiny = from_bits(0x3870000000000000ULL);
    uint32_t hx = high_word(x);
    uint32_t ix = hx & 0x7fffffff;
    if (ix >= 0x3ff00000) {
        uint32_t lx = low_word(x);
        if (((ix - 0x3ff00000) | lx) == 0) {
            if ((hx >> 31) != 0) return 2. * PIO2_HI + tiny;
            return 0.;
        }
        return 0. / (x - x);
    }
    if (ix < 0x3fe00000) {
        if (ix <= 0x3c600000) return PIO2_HI + tiny;
        return PIO2_HI - (x - (PIO2_LO - x * rational(x * x)));
    }
    if ((hx >> 31) != 0) {
        double z = (1.0 + x) * 0.5;
        double s = sqrt(z);
        double w = rational(z) * s - PIO2_LO;
        return 2. * (PIO2_HI - (s + w));
    }
    double z = (1.0 - x) * 0.5;
    double s = sqrt(z);
    double df = without_low_word(s);
    double c = (z - df * df) / (s + df);
    double w = rational(z) * s + c;
    return 2. * (df + w);
}

static const double ATANHI[4] = {
    4.63647609000806093515e-01, 7.85398163397448278999e-01,
    9.82793723247329054082e-01, 1.57079632679489655800e+00,
};
static const double ATANLO[4] = {
    2.26987774529616870924e-17, 3.06161699786838301793e-17,
    1.39033110312309984516e-17, 6.12323399573676603587e-17,
};
static const double AT[11] = {
    3.33333333333329318027e-01,  -1.99999999998764832476e-01, 1.42857142725034663711e-01,
    -1.11111104054623557880e-01, 9.09088713343650656196e-02,  -7.69187620504482999495e-02,
    6.66107313738753120669e-02,  -5.83357013379057348645e-02, 4.97687799461593236017e-02,
    -3.65315727442169155270e-02, 1.62858201153657823623e-02,
};

double pumpkin_fdlibm_atan(double x) {
    uint32_t ix = high_word(x);
    uint32_t sign = ix >> 31;
    ix &= 0x7fffffff;
    if (ix >= 0x44100000) {
        if (isnan(x)) return x;
        double z = ATANHI[3] + from_bits(0x03800000ULL);
        return sign != 0 ? -z : z;
    }
    int id;
    if (ix < 0x3fdc0000) {
        if (ix < 0x3e400000) return x;
        id = -1;
    } else {
        x = fabs(x);
        if (ix < 0x3ff30000) {
            if (ix < 0x3fe60000) {
                x = (2. * x - 1.) / (2. + x);
                id = 0;
            } else {
                x = (x - 1.) / (x + 1.);
                id = 1;
            }
        } else if (ix < 0x40038000) {
            x = (x - 1.5) / (1. + 1.5 * x);
            id = 2;
        } else {
            x = -1. / x;
            id = 3;
        }
    }
    double z = x * x;
    double w = z * z;
    double s1 = z * (AT[0] + w * (AT[2] + w * (AT[4] + w * (AT[6] + w * (AT[8] + w * AT[10])))));
    double s2 = w * (AT[1] + w * (AT[3] + w * (AT[5] + w * (AT[7] + w * AT[9]))));
    if (id < 0) return x - x * (s1 + s2);
    z = ATANHI[id] - (x * (s1 + s2) - ATANLO[id] - x);
    return sign != 0 ? -z : z;
}
