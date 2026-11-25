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

    private static final java.util.List<Integer> TABLE = new java.util.ArrayList<>();
    private static final java.util.Map<String, Integer> NAMES = new java.util.HashMap<>();
    private static final java.util.List<Integer> GROWN = new java.util.ArrayList<>();
    private static final Runnable GROW;
    static {
        TABLE.add(1);
        TABLE.add(2);
        TABLE.add(3);
        NAMES.put("a", 10);
        java.util.ArrayList<Box> captured = new java.util.ArrayList<>();
        GROW = () -> captured.add(new Box(1));
    }

    /** Reads a list and a map the initializer built. */
    public static int tableSum(int n) {
        int total = 0;
        for (int value : TABLE) {
            total += value;
        }
        return total + NAMES.getOrDefault("a", 0) + NAMES.size() * n;
    }

    /** Changes a list the initializer made: the module refuses it, the JVM runs it. */
    public static int staticGrown(int n) {
        GROWN.add(n);
        return GROWN.size();
    }

    /** A lambda of the initializer that changes the list it captured. */
    public static int capturedGrow(int n) {
        GROW.run();
        return n;
    }
}
