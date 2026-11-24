package fixture;

class Rejected extends RuntimeException {
    final int code;
    Rejected(String message, int code) { super(message); this.code = code; }
}

final class Worse extends Rejected {
    Worse(int code) { super("worse", code); }
}

public final class Exceptions {
    private static int check(int n) {
        if (n < 0) throw new IllegalArgumentException("negative: " + n);
        if (n > 1000) throw new Worse(n);
        if ((n & 15) == 15) throw new Rejected("fifteen", n);
        return n * 2;
    }

    /** Lets Rejected, Worse and IllegalArgumentException escape. */
    public static int escapes(int n) {
        return check(n) + 1;
    }

    public static int caught(int n) {
        try {
            return check(n);
        } catch (Worse e) {
            return -e.code;
        } catch (Rejected e) {
            return e.getMessage().length() * 100 + e.code;
        } catch (IllegalArgumentException e) {
            return e.getMessage().hashCode();
        }
    }

    /** Catches what the JVM raises: division by zero, a bad index, a null array. */
    public static int raised(int a, int b) {
        int[] values = (a & 1) == 0 ? new int[3] : null;
        try {
            values[b & 3] = a / b;
            return values[b & 3];
        } catch (ArithmeticException e) {
            return -1;
        } catch (ArrayIndexOutOfBoundsException e) {
            return -2;
        } catch (RuntimeException e) {
            return e instanceof NullPointerException ? -3 : -4;
        }
    }

    public static int cleaned(int n) {
        int[] log = new int[2];
        try {
            try {
                log[0] = check(n);
            } finally {
                log[1] = 7;
            }
        } catch (RuntimeException e) {
            log[0] = -1;
        }
        return log[0] * 10 + log[1];
    }

    /** Throws ArithmeticException again from the handler. */
    public static int rethrown(int n) {
        try {
            return 100 / n;
        } catch (ArithmeticException e) {
            throw new IllegalStateException("no zero", e);
        }
    }

    public static int loops(int n) {
        int total = 0;
        for (int i = 0; i < (n & 31); i++) {
            try {
                total += check(i * 67);
            } catch (Rejected e) {
                total -= e.code;
            }
        }
        return total;
    }
}
