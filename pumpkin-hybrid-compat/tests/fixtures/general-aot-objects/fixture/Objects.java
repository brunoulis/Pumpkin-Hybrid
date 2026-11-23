package fixture;

final class Point {
    int x;
    int y;
    Point(int x, int y) { this.x = x; this.y = y; }
    int dot(Point other) { return x * other.x + y * other.y; }
    Point plus(Point other) { return new Point(x + other.x, y + other.y); }
}

final class Small {
    byte b;
    char c;
    short s;
    boolean z;
    long l;
    double d;
}

final class Node {
    long value;
    Node next;
    Node(long value, Node next) { this.value = value; this.next = next; }
}

public final class Objects {
    public static int dot(int a, int b, int c, int d) {
        return new Point(a, b).dot(new Point(c, d));
    }

    public static int sumX(int a, int b, int n) {
        Point p = new Point(0, 0);
        Point step = new Point(a, b);
        for (int i = 0; i < (n & 15); i++) {
            p = p.plus(step);
        }
        return p.x - p.y;
    }

    public static int narrow(int v) {
        Small s = new Small();
        s.b = (byte) v;
        s.c = (char) v;
        s.s = (short) v;
        s.z = (v & 1) != 0;
        s.l = v * 3L;
        s.d = v / 7.0;
        return s.b + s.c * 3 + s.s * 5 + (s.z ? 11 : 13) + (int) (s.l % 1000) + (int) s.d;
    }

    public static long list(int n) {
        Node head = null;
        for (int i = 0; i < (n & 63); i++) {
            head = new Node(i * (long) n, head);
        }
        long sum = 0;
        for (Node node = head; node != null; node = node.next) {
            sum += node.value;
        }
        return sum;
    }

    /** Dereferences null when n is odd. */
    public static int npe(int n) {
        Point p = (n & 1) == 0 ? new Point(n, n) : null;
        return p.x + 1;
    }

    /** Allocates far more than one arena when n is large. */
    public static long many(int n) {
        Node head = null;
        for (int i = 0; i < (n & 0x3ffff); i++) {
            head = new Node(i, head);
        }
        return head == null ? -1 : head.value;
    }

    public static boolean same(int n) {
        Point a = new Point(n, n);
        Point b = (n & 1) == 0 ? a : new Point(n, n);
        return a == b;
    }
}
