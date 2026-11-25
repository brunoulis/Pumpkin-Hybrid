package fixture;

import java.util.ArrayList;
import java.util.List;

class Cell {
    final int x, y;
    Cell(int x, int y) { this.x = x; this.y = y; }
    @Override public boolean equals(Object other) {
        return other instanceof Cell cell && cell.x == x && cell.y == y;
    }
    @Override public int hashCode() { return 31 * x + y; }
}

final class Marked extends Cell {
    Marked(int x, int y) { super(x, y); }
}

final class Token {
    final int value;
    Token(int value) { this.value = value; }
}

/** Its `equals` does not compile (synchronized): calls through `Object` report it unsupported. */
final class Locked {
    final int value;
    Locked(int value) { this.value = value; }
    @Override public synchronized boolean equals(Object other) { return other instanceof Locked locked && locked.value == value; }
    @Override public int hashCode() { return value; }
}

public final class Equality {
    public static int objects(int a, int b) {
        Object first = new Cell(a, b);
        Object second = new Marked(a, b);
        Object third = new Token(a);
        return (first.equals(second) ? 1 : 0) | (second.equals(first) ? 2 : 0)
            | (third.equals(new Token(a)) ? 4 : 0) | (third.equals(third) ? 8 : 0)
            | (first.hashCode() == second.hashCode() ? 16 : 0) | (first.equals(null) ? 32 : 0);
    }

    public static int searched(int n) {
        List<Object> values = new ArrayList<>();
        values.add("w" + (n & 3));
        values.add(n & 7);
        values.add(new Cell(n, 1));
        values.add(null);
        values.add((long) n);
        int found = values.indexOf(n & 7) * 1000 + values.indexOf("w" + (n & 3)) * 100
            + values.indexOf(new Marked(n, 1)) * 10 + values.indexOf(null);
        boolean removed = values.remove(Long.valueOf(n));
        return found * 2 + (removed ? 1 : 0) + (values.contains((long) n) ? 7 : 0) + values.size() * 3;
    }

    public static int hashed(int n) {
        Object o = (n & 1) == 0 ? new Cell(n, -n) : Integer.valueOf(n);
        return o.hashCode();
    }

    public static int locked(int n) {
        Object a = new Locked(n);
        return a.equals(new Locked(n)) ? 1 : 0;
    }
}
