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

class Base {
    static final int[] SQUARES = new int[16];
    static int touched;
    static {
        for (int i = 0; i < SQUARES.length; i++) SQUARES[i] = i * i;
        touched = 1;
    }
}

final class Table extends Base {
    static final Point ORIGIN = new Point(3, 4);
    static final long SEED = 0x5DEECE66DL;
    static double scale = 0.75;
    static int calls;
    static {
        touched += 10;
    }
}

final class Broken {
    static final int VALUE = 7 / (Table.calls - Table.calls);
}

abstract class Shape {
    int scale;
    Shape(int scale) { this.scale = scale; }
    abstract long area();
    long weight() { return area() * 3 + scale; }
    private int secret() { return scale * 7; }
    int reveal() { return secret(); }
}

class Rect extends Shape {
    int w, h;
    Rect(int scale, int w, int h) { super(scale); this.w = w; this.h = h; }
    long area() { return (long) w * h * scale; }
}

final class Square extends Rect {
    Square(int scale, int side) { super(scale, side, side); }
    @Override long area() { return super.area() + 1; }
    @Override long weight() { return super.weight() - w; }
}

final class Tri extends Shape {
    int base, height;
    Tri(int scale, int base, int height) { super(scale); this.base = base; this.height = height; }
    long area() { return (long) base * height * scale / 2; }
}

interface Op {
    int apply(int a, int b);
}

final class Add implements Op {
    public int apply(int a, int b) { return a + b; }
}

final class Mul implements Op {
    int bias;
    Mul(int bias) { this.bias = bias; }
    public int apply(int a, int b) { return a * b + bias; }
}

final class Counter {
    int count;
    java.util.function.IntUnaryOperator adder() { return v -> v + count++; }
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

    public static int sumTo(int n) {
        int[] values = new int[n & 255];
        for (int i = 0; i < values.length; i++) values[i] = i * i - n;
        int sum = 0;
        for (int value : values) sum += value;
        return sum;
    }

    public static int narrowArrays(int v) {
        byte[] b = new byte[2];
        boolean[] z = new boolean[2];
        char[] c = new char[1];
        short[] s = new short[1];
        b[1] = (byte) v;
        z[1] = (v & 1) != 0;
        c[0] = (char) v;
        s[0] = (short) v;
        return b[1] * 7 + (z[1] ? 3 : 5) + c[0] + s[0] * 11;
    }

    public static double wide(int n) {
        long[] l = new long[3];
        double[] d = new double[3];
        for (int i = 0; i < 3; i++) { l[i] = (long) n << i; d[i] = n / (i + 1.5); }
        return l[0] + l[1] + l[2] + d[0] * d[1] - d[2];
    }

    public static int grid(int n) {
        int[][] cells = new int[3][];
        for (int i = 0; i < 3; i++) {
            cells[i] = new int[i + 1];
            for (int j = 0; j <= i; j++) cells[i][j] = n * i + j;
        }
        return cells[2][2] - cells[1][0] + cells.length;
    }

    public static int points(int n) {
        Point[] ps = new Point[4];
        for (int i = 0; i < ps.length; i++) ps[i] = new Point(i, n - i);
        int total = 0;
        for (Point p : ps) total += p.dot(ps[0]);
        return total;
    }

    /** Throws NegativeArraySizeException for negative n. */
    public static int sized(int n) {
        return new int[n % 100].length;
    }

    /** Throws ArrayIndexOutOfBoundsException outside 0..4. */
    public static int index(int n) {
        int[] values = {1, 2, 3, 4, 5};
        return values[n];
    }

    /** Throws NullPointerException when n is odd. */
    public static int nullArray(int n) {
        int[] values = (n & 1) == 0 ? new int[n & 7] : null;
        return values.length;
    }

    public static int square(int n) {
        return Table.SQUARES[n & 15] + Table.ORIGIN.dot(Table.ORIGIN) + Base.touched;
    }

    public static long counter(int n) {
        Table.calls++;
        Table.scale *= 1.0;
        return (Table.SEED ^ n) + (long) (n * Table.scale);
    }

    /** Its class initializer always divides by zero. */
    public static int broken(int n) {
        return Broken.VALUE + n;
    }

    private static Shape pick(int n) {
        switch (n & 3) {
            case 0: return new Rect(n & 7, n >> 3 & 15, n >> 7 & 15);
            case 1: return new Square(n & 7, n >> 3 & 31);
            case 2: return new Tri(n & 7, n >> 3 & 15, n >> 7 & 15);
            default: return null;
        }
    }

    public static long shapes(int n) {
        Shape s = pick(n);
        return s.area() * 1000 + s.weight() + s.reveal();
    }

    public static int kinds(int n) {
        Shape s = pick(n);
        return (s instanceof Rect ? 1 : 0) + (s instanceof Square ? 2 : 0) + (s instanceof Tri ? 4 : 0)
            + (s instanceof Shape ? 8 : 0);
    }

    /** Throws ClassCastException for triangles. */
    public static int width(int n) {
        Shape s = pick(n);
        return ((Rect) s).w + s.scale;
    }

    public static long total(int n) {
        Shape[] all = new Shape[3];
        for (int i = 0; i < all.length; i++) all[i] = pick(n + i);
        long sum = 0;
        for (Shape s : all) if (s != null) sum += s.weight();
        return sum;
    }

    private static int larger(int a, int b) { return a > b ? a : b - a; }

    private static Op op(int n) {
        int k = n >> 2;
        switch (n & 3) {
            case 0: return new Add();
            case 1: return new Mul(k);
            case 2: return (a, b) -> a - b * k;
            default: return Objects::larger;
        }
    }

    public static int ops(int n, int a, int b) {
        Op o = op(n);
        return o.apply(a, b) + (o instanceof Add ? 1000 : 0);
    }

    public static int fold(int n) {
        Op[] all = {op(n), op(n + 1), op(n + 2), op(n + 3)};
        int acc = n;
        for (Op o : all) acc = o.apply(acc, 3);
        return acc;
    }

    public static int counted(int n) {
        Counter c = new Counter();
        java.util.function.IntUnaryOperator f = c.adder();
        int total = 0;
        for (int i = 0; i < (n & 15); i++) total += f.applyAsInt(i);
        return total + c.count;
    }

    public static long fill(int n) {
        long[] values = new long[8];
        java.util.function.IntToLongFunction square = i -> (long) i * i * n;
        java.util.function.Consumer<long[]> write = a -> { for (int i = 0; i < a.length; i++) a[i] = square.applyAsLong(i); };
        write.accept(values);
        long sum = 0;
        for (long v : values) sum += v;
        return sum;
    }
}
