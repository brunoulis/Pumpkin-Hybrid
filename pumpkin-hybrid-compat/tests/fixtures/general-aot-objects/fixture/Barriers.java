package fixture;

public final class Barriers {
    static final class Box {
        final int v;
        Box(int v) { this.v = v; }
    }

    /** Made by the initializer, so it lives as long as the module. */
    private static final Box KEPT = new Box(5);
    private static Box last;
    private static final Box[] SLOTS = new Box[2];

    /** Reads an object the initializer stored. */
    public static int kept(int n) {
        return KEPT.v + n;
    }

    /** Stores a call's object into a static field: the module refuses it, the JVM runs it. */
    public static int stored(int n) {
        last = new Box(n);
        return last.v;
    }

    /** Stores a call's object into a static array. */
    public static int holder(int n) {
        SLOTS[n & 1] = new Box(n);
        return SLOTS[n & 1].v;
    }
}
