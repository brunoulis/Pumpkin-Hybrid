/* A node of a `Regex`: see there. */
package pumpkin.library;

final class RegexNode {
    static final int CHAR = 0;
    static final int CLASS = 1;
    static final int ANY = 2;
    static final int START = 3;
    static final int END = 4;
    static final int SEQ = 5;
    static final int ALT = 6;
    static final int GROUP = 7;
    static final int REPEAT = 8;

    final int kind;
    char c;
    /** A class's ranges, `low, high` pairs, and whether it is negated. */
    char[] ranges = new char[0];
    boolean negated;
    RegexNode[] items = new RegexNode[0];
    int group;
    int min;
    int max;
    boolean greedy;
    /** `?`, which Java makes a branch rather than a loop: `(x|)` or, lazy, `(|x)`. */
    boolean optional;
    /** What a `(?:...)` holds, which Java repeats as a group. */
    boolean grouped;
    RegexNode atom;

    private RegexNode(int kind) {
        this.kind = kind;
    }

    static RegexNode of(int kind) {
        return new RegexNode(kind);
    }

    static RegexNode character(char c) {
        RegexNode node = new RegexNode(CHAR);
        node.c = c;
        return node;
    }

    static RegexNode group(RegexNode inner, int number) {
        RegexNode node = new RegexNode(GROUP);
        node.atom = inner;
        node.group = number;
        return node;
    }

    static RegexNode repeat(RegexNode atom, int min, int max, boolean greedy) {
        RegexNode node = new RegexNode(REPEAT);
        node.atom = atom;
        node.min = min;
        node.max = max;
        node.greedy = greedy;
        return node;
    }

    static RegexNode digits(boolean negated) {
        RegexNode node = new RegexNode(CLASS);
        node.range('0', '9');
        node.negated = negated;
        return node;
    }

    static RegexNode word(boolean negated) {
        RegexNode node = new RegexNode(CLASS);
        node.range('a', 'z');
        node.range('A', 'Z');
        node.range('_', '_');
        node.range('0', '9');
        node.negated = negated;
        return node;
    }

    static RegexNode space(boolean negated) {
        RegexNode node = new RegexNode(CLASS);
        node.range(' ', ' ');
        node.range('\t', '\r');
        node.negated = negated;
        return node;
    }

    /**
     * `\R`: `\r\n` or one of `\n \x0B \f \r \u0085 \u2028 \u2029`.
     * shortcut: Java's `\R` is atomic and never gives a `\r\n` back to match the `\r` alone;
     * this branch may, which only a pattern that fails after a `\r\n` tells apart.
     */
    static RegexNode linebreak() {
        RegexNode pair = new RegexNode(SEQ);
        pair.add(character('\r'));
        pair.add(character('\n'));
        RegexNode single = new RegexNode(CLASS);
        single.range('\n', '\r');
        single.range('\u0085', '\u0085');
        single.range('\u2028', '\u2029');
        RegexNode node = new RegexNode(ALT);
        node.add(pair);
        node.add(single);
        return node;
    }

    void add(RegexNode item) {
        RegexNode[] more = new RegexNode[items.length + 1];
        for (int i = 0; i < items.length; i++) {
            more[i] = items[i];
        }
        more[items.length] = item;
        items = more;
    }

    void range(char low, char high) {
        char[] more = new char[ranges.length + 2];
        for (int i = 0; i < ranges.length; i++) {
            more[i] = ranges[i];
        }
        more[ranges.length] = low;
        more[ranges.length + 1] = high;
        ranges = more;
    }

    /** Adds `\d`, `\w` or `\s` inside a class; a negated one is unsupported there. */
    void include(RegexNode other) {
        if (other.negated) {
            Regex.unsupported();
        }
        for (int i = 0; i < other.ranges.length; i += 2) {
            range(other.ranges[i], other.ranges[i + 1]);
        }
    }

    /**
     * The fixed width of what the node matches, as Java's `study` finds it deterministic: -1
     * for a branch, `?` or a repetition whose bounds differ.
     */
    int width() {
        switch (kind) {
            case CHAR:
            case CLASS:
            case ANY:
                return 1;
            case START:
            case END:
                return 0;
            case SEQ: {
                int total = 0;
                for (RegexNode item : items) {
                    int w = item.width();
                    if (w < 0) {
                        return -1;
                    }
                    total += w;
                }
                return total;
            }
            case ALT:
                return -1;
            case GROUP:
                return atom.width();
            default: {
                int w = atom.width();
                return min == max && w >= 0 ? w * min : -1;
            }
        }
    }

    /** The shortest match's length. */
    int minimum() {
        switch (kind) {
            case CHAR:
            case CLASS:
            case ANY:
                return 1;
            case START:
            case END:
                return 0;
            case SEQ: {
                int total = 0;
                for (RegexNode item : items) {
                    total += item.minimum();
                }
                return total;
            }
            case ALT: {
                int least = Integer.MAX_VALUE;
                for (RegexNode item : items) {
                    least = Math.min(least, item.minimum());
                }
                return least;
            }
            case GROUP:
                return atom.minimum();
            default:
                return min == 0 ? 0 : atom.minimum() * Math.min(min, 1000);
        }
    }

    /** Whether a capturing group is in the node. */
    boolean captures() {
        if (kind == GROUP) {
            return true;
        }
        for (RegexNode item : items) {
            if (item.captures()) {
                return true;
            }
        }
        return atom != null && atom.captures();
    }

    boolean accepts(char x) {
        if (kind == CHAR) {
            return x == c;
        }
        if (kind == ANY) {
            return x != '\n' && x != '\r' && x != '\u0085' && x != ' ' && x != ' ';
        }
        boolean inside = false;
        for (int i = 0; i < ranges.length; i += 2) {
            if (x >= ranges[i] && x <= ranges[i + 1]) {
                inside = true;
                break;
            }
        }
        return inside != negated;
    }
}
