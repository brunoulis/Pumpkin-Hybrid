package fixture;

interface Scaled {
    int base();
    default int scaled(int k) { return clampTo(base() * k); }
    private int clampTo(int v) { return Math.max(-1000, Math.min(1000, v)); }
}

final class Plainly implements Scaled {
    final int b;
    Plainly(int b) { this.b = b; }
    public int base() { return b; }
}

final class Doubled implements Scaled {
    final int b;
    Doubled(int b) { this.b = b; }
    public int base() { return b; }
    @Override public int scaled(int k) { return Scaled.super.scaled(k) * 2; }
}

public final class Builders {
    public static int defaults(int n, int k) {
        Scaled s = (n & 1) == 0 ? new Plainly(n) : new Doubled(n);
        return s.scaled(k);
    }

    public static int built(int n, long l, char c, boolean z) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < (n & 7); i++) sb.append(i).append(',');
        sb.append(l).append(c).append(z).append((String) null).append("ñ");
        String s = sb.toString();
        return s.hashCode() * 31 + s.length() + sb.length();
    }

    /** Throws NegativeArraySizeException for a negative capacity. */
    public static int capacity(int n) {
        StringBuilder sb = new StringBuilder(n % 50);
        sb.append("x").append(n);
        return sb.length();
    }

    /** Throws StringIndexOutOfBoundsException past the end and NullPointerException for the null word. */
    public static int seeded(int n, int i) {
        String seed = (n & 3) == 3 ? null : "seed" + n;
        StringBuilder sb = new StringBuilder(seed);
        sb.append('!');
        return sb.charAt(i) + sb.toString().length();
    }
}
