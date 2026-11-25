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

/* java.util.TreeMap: the red-black tree of the JDK (Cormen, Leiserson and Rivest), with the
 * map's layout [id, root, size, modCount, comparator, head, tail, mark, load] and the hash
 * map's nodes [id, color, key, value, left, right, parent]. `compare` is the module's
 * `compare(map, a, b, status, arena)`; a status left set by it stops the operation. */

typedef int64_t (*pumpkin_compare)(int64_t, int64_t, int64_t, int64_t, int64_t);
typedef int64_t *node_t;

enum { ROOT = 1, SIZE = 2, MODS = 3 };
enum { COLOR = 1, KEY = 2, VALUE = 3, LEFT = 4, RIGHT = 5, PARENT = 6, NODE_WORDS = 7 };
enum { RED = 0, BLACK = 1, ARENA_FULL = 3 };

static node_t ptr(int64_t word) { return (node_t)(intptr_t)word; }
static int64_t word(node_t node) { return (int64_t)(intptr_t)node; }
static int failed(int64_t status) { return *(int32_t *)(intptr_t)status != 0; }

static int color_of(node_t p) { return p ? (int)p[COLOR] : BLACK; }
static node_t parent_of(node_t p) { return p ? ptr(p[PARENT]) : 0; }
static void set_color(node_t p, int c) { if (p) p[COLOR] = c; }
static node_t left_of(node_t p) { return p ? ptr(p[LEFT]) : 0; }
static node_t right_of(node_t p) { return p ? ptr(p[RIGHT]) : 0; }

static void rotate_left(int64_t *map, node_t p) {
    if (!p) return;
    node_t r = ptr(p[RIGHT]);
    p[RIGHT] = r[LEFT];
    if (r[LEFT]) ptr(r[LEFT])[PARENT] = word(p);
    r[PARENT] = p[PARENT];
    if (!p[PARENT]) map[ROOT] = word(r);
    else if (ptr(ptr(p[PARENT])[LEFT]) == p) ptr(p[PARENT])[LEFT] = word(r);
    else ptr(p[PARENT])[RIGHT] = word(r);
    r[LEFT] = word(p);
    p[PARENT] = word(r);
}

static void rotate_right(int64_t *map, node_t p) {
    if (!p) return;
    node_t l = ptr(p[LEFT]);
    p[LEFT] = l[RIGHT];
    if (l[RIGHT]) ptr(l[RIGHT])[PARENT] = word(p);
    l[PARENT] = p[PARENT];
    if (!p[PARENT]) map[ROOT] = word(l);
    else if (ptr(ptr(p[PARENT])[RIGHT]) == p) ptr(p[PARENT])[RIGHT] = word(l);
    else ptr(p[PARENT])[LEFT] = word(l);
    l[RIGHT] = word(p);
    p[PARENT] = word(l);
}

static void fix_after_insertion(int64_t *map, node_t x) {
    x[COLOR] = RED;
    while (x && x != ptr(map[ROOT]) && ptr(x[PARENT])[COLOR] == RED) {
        if (parent_of(x) == left_of(parent_of(parent_of(x)))) {
            node_t y = right_of(parent_of(parent_of(x)));
            if (color_of(y) == RED) {
                set_color(parent_of(x), BLACK);
                set_color(y, BLACK);
                set_color(parent_of(parent_of(x)), RED);
                x = parent_of(parent_of(x));
            } else {
                if (x == right_of(parent_of(x))) {
                    x = parent_of(x);
                    rotate_left(map, x);
                }
                set_color(parent_of(x), BLACK);
                set_color(parent_of(parent_of(x)), RED);
                rotate_right(map, parent_of(parent_of(x)));
            }
        } else {
            node_t y = left_of(parent_of(parent_of(x)));
            if (color_of(y) == RED) {
                set_color(parent_of(x), BLACK);
                set_color(y, BLACK);
                set_color(parent_of(parent_of(x)), RED);
                x = parent_of(parent_of(x));
            } else {
                if (x == left_of(parent_of(x))) {
                    x = parent_of(x);
                    rotate_right(map, x);
                }
                set_color(parent_of(x), BLACK);
                set_color(parent_of(parent_of(x)), RED);
                rotate_left(map, parent_of(parent_of(x)));
            }
        }
    }
    ptr(map[ROOT])[COLOR] = BLACK;
}

static void fix_after_deletion(int64_t *map, node_t x) {
    while (x != ptr(map[ROOT]) && color_of(x) == BLACK) {
        if (x == left_of(parent_of(x))) {
            node_t sib = right_of(parent_of(x));
            if (color_of(sib) == RED) {
                set_color(sib, BLACK);
                set_color(parent_of(x), RED);
                rotate_left(map, parent_of(x));
                sib = right_of(parent_of(x));
            }
            if (color_of(left_of(sib)) == BLACK && color_of(right_of(sib)) == BLACK) {
                set_color(sib, RED);
                x = parent_of(x);
            } else {
                if (color_of(right_of(sib)) == BLACK) {
                    set_color(left_of(sib), BLACK);
                    set_color(sib, RED);
                    rotate_right(map, sib);
                    sib = right_of(parent_of(x));
                }
                set_color(sib, color_of(parent_of(x)));
                set_color(parent_of(x), BLACK);
                set_color(right_of(sib), BLACK);
                rotate_left(map, parent_of(x));
                x = ptr(map[ROOT]);
            }
        } else {
            node_t sib = left_of(parent_of(x));
            if (color_of(sib) == RED) {
                set_color(sib, BLACK);
                set_color(parent_of(x), RED);
                rotate_right(map, parent_of(x));
                sib = left_of(parent_of(x));
            }
            if (color_of(right_of(sib)) == BLACK && color_of(left_of(sib)) == BLACK) {
                set_color(sib, RED);
                x = parent_of(x);
            } else {
                if (color_of(left_of(sib)) == BLACK) {
                    set_color(right_of(sib), BLACK);
                    set_color(sib, RED);
                    rotate_left(map, sib);
                    sib = left_of(parent_of(x));
                }
                set_color(sib, color_of(parent_of(x)));
                set_color(parent_of(x), BLACK);
                set_color(left_of(sib), BLACK);
                rotate_right(map, parent_of(x));
                x = ptr(map[ROOT]);
            }
        }
    }
    set_color(x, BLACK);
}

/* The in-order successor and predecessor, or null. */
int64_t pumpkin_tree_next(int64_t at) {
    node_t t = ptr(at);
    if (!t) return 0;
    if (t[RIGHT]) {
        node_t p = ptr(t[RIGHT]);
        while (p[LEFT]) p = ptr(p[LEFT]);
        return word(p);
    }
    node_t p = ptr(t[PARENT]), ch = t;
    while (p && ch == ptr(p[RIGHT])) {
        ch = p;
        p = ptr(p[PARENT]);
    }
    return word(p);
}

static int64_t previous(int64_t at) {
    node_t t = ptr(at);
    if (!t) return 0;
    if (t[LEFT]) {
        node_t p = ptr(t[LEFT]);
        while (p[RIGHT]) p = ptr(p[RIGHT]);
        return word(p);
    }
    node_t p = ptr(t[PARENT]), ch = t;
    while (p && ch == ptr(p[LEFT])) {
        ch = p;
        p = ptr(p[PARENT]);
    }
    return word(p);
}

/* The first node, or with `last` the last one. */
int64_t pumpkin_tree_first(int64_t map, int64_t last) {
    node_t p = ptr(ptr(map)[ROOT]);
    if (p) while (p[last ? RIGHT : LEFT]) p = ptr(p[last ? RIGHT : LEFT]);
    return word(p);
}

/* `getEntry`: the node of `key`, or null. */
int64_t pumpkin_tree_find(int64_t map, int64_t key, pumpkin_compare compare, int64_t status,
                          int64_t arena) {
    node_t p = ptr(ptr(map)[ROOT]);
    while (p) {
        int64_t cmp = compare(map, key, p[KEY], status, arena);
        if (failed(status)) return 0;
        if (cmp < 0) p = ptr(p[LEFT]);
        else if (cmp > 0) p = ptr(p[RIGHT]);
        else return word(p);
    }
    return 0;
}

/* `getCeilingEntry` (mode 0), `getHigherEntry` (1), `getFloorEntry` (2) and
 * `getLowerEntry` (3). Floor and lower are ceiling and higher with the order reversed. */
int64_t pumpkin_tree_near(int64_t map, int64_t key, int64_t mode, pumpkin_compare compare,
                          int64_t status, int64_t arena) {
    node_t p = ptr(ptr(map)[ROOT]);
    int up = mode < 2, strict = (int)(mode & 1);
    int toward = up ? LEFT : RIGHT, away = up ? RIGHT : LEFT;
    while (p) {
        int64_t cmp = compare(map, key, p[KEY], status, arena);
        if (failed(status)) return 0;
        if (!up) cmp = -cmp;
        if (cmp < 0) {
            if (!p[toward]) return word(p);
            p = ptr(p[toward]);
        } else if (cmp > 0 || strict) {
            if (!p[away]) return up ? pumpkin_tree_next(word(p)) : previous(word(p));
            p = ptr(p[away]);
        } else {
            return word(p);
        }
    }
    return 0;
}

/* `put(key, value, replaceOld)`: the old value, or null after inserting. */
int64_t pumpkin_tree_put(int64_t map, int64_t key, int64_t value, int64_t only,
                         pumpkin_compare compare, int64_t node_id, int64_t status,
                         int64_t arena) {
    int64_t *m = ptr(map);
    node_t t = ptr(m[ROOT]), parent = 0;
    int64_t cmp = 0;
    if (!t) {
        /* `addEntryToEmptyMap` checks the key's type and nullness. */
        compare(map, key, key, status, arena);
        if (failed(status)) return 0;
    }
    while (t) {
        parent = t;
        cmp = compare(map, key, t[KEY], status, arena);
        if (failed(status)) return 0;
        if (cmp < 0) {
            t = ptr(t[LEFT]);
        } else if (cmp > 0) {
            t = ptr(t[RIGHT]);
        } else {
            int64_t old = t[VALUE];
            if (!only || !old) t[VALUE] = value;
            return old;
        }
    }
    int64_t *a = ptr(arena);
    int64_t bytes = NODE_WORDS * 8;
    if ((uint64_t)(a[0] + bytes) > (uint64_t)a[1]) {
        *(int32_t *)(intptr_t)status = ARENA_FULL;
        return 0;
    }
    node_t e = ptr(a[0]);
    a[0] += bytes;
    e[0] = node_id;
    e[COLOR] = BLACK;
    e[KEY] = key;
    e[VALUE] = value;
    e[PARENT] = word(parent);
    if (!parent) {
        m[ROOT] = word(e);
    } else {
        if (cmp < 0) parent[LEFT] = word(e);
        else parent[RIGHT] = word(e);
        fix_after_insertion(m, e);
    }
    m[SIZE]++;
    m[MODS]++;
    return 0;
}

/* `deleteEntry`: a node with two children takes its successor's key and value, and the
 * successor leaves the tree, as in the JDK. */
void pumpkin_tree_delete(int64_t map, int64_t at) {
    int64_t *m = ptr(map);
    node_t p = ptr(at);
    m[MODS]++;
    m[SIZE]--;
    if (p[LEFT] && p[RIGHT]) {
        node_t s = ptr(pumpkin_tree_next(at));
        p[KEY] = s[KEY];
        p[VALUE] = s[VALUE];
        p = s;
    }
    node_t replacement = ptr(p[LEFT] ? p[LEFT] : p[RIGHT]);
    if (replacement) {
        replacement[PARENT] = p[PARENT];
        if (!p[PARENT]) m[ROOT] = word(replacement);
        else if (p == ptr(ptr(p[PARENT])[LEFT])) ptr(p[PARENT])[LEFT] = word(replacement);
        else ptr(p[PARENT])[RIGHT] = word(replacement);
        p[LEFT] = p[RIGHT] = p[PARENT] = 0;
        if (p[COLOR] == BLACK) fix_after_deletion(m, replacement);
    } else if (!p[PARENT]) {
        m[ROOT] = 0;
    } else {
        if (p[COLOR] == BLACK) fix_after_deletion(m, p);
        if (p[PARENT]) {
            if (p == ptr(ptr(p[PARENT])[LEFT])) ptr(p[PARENT])[LEFT] = 0;
            else if (p == ptr(ptr(p[PARENT])[RIGHT])) ptr(p[PARENT])[RIGHT] = 0;
            p[PARENT] = 0;
        }
    }
}

/* Natural order of the boxes, by kind: Integer and Long as `compare`, Short, Byte and
 * Character as the difference, Boolean false before true. */
int64_t pumpkin_compare_box(int64_t kind, int64_t a, int64_t b) {
    if (kind == 1) {
        int64_t x = ptr(a)[1], y = ptr(b)[1];
        return x < y ? -1 : x > y;
    }
    int32_t x = *(int32_t *)(intptr_t)(a + 8), y = *(int32_t *)(intptr_t)(b + 8);
    switch (kind) {
    case 0: return x < y ? -1 : x > y;
    case 5: return x == y ? 0 : (x ? 1 : -1);
    default: return (int64_t)x - (int64_t)y;
    }
}

/* `String.compareTo`: the first differing unit, or the length difference. */
int64_t pumpkin_compare_string(int64_t a, int64_t b) {
    int64_t x = ptr(a)[1], y = ptr(b)[1];
    int32_t lx = *(int32_t *)(intptr_t)x, ly = *(int32_t *)(intptr_t)y;
    const uint16_t *ux = (const uint16_t *)(intptr_t)(x + 8);
    const uint16_t *uy = (const uint16_t *)(intptr_t)(y + 8);
    int32_t n = lx < ly ? lx : ly;
    for (int32_t k = 0; k < n; k++) {
        if (ux[k] != uy[k]) return (int64_t)ux[k] - (int64_t)uy[k];
    }
    return (int64_t)lx - (int64_t)ly;
}
