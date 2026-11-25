package fixture;

public final class Initialized {
    static final class Counter {
        static final int BASE;
        static { BASE = 40; }
        final int value;
        Counter(int v) { value = v + BASE; }
    }

    static class Parent {
        static int order;
        static { order = order * 10 + 1; }
        int p = 3;
    }

    static final class Child extends Parent {
        static { order = order * 10 + 2; }
        int c = 4;
    }

    static final class Singleton {
        static final Singleton INSTANCE = new Singleton(7);
        final int x;
        Singleton(int x) { this.x = x; }
        int plus(int n) { return x + n; }
    }

    static final class Failing {
        static { if (Initialized.always()) throw new IllegalStateException(); }
        int v;
    }

    static boolean always() { return true; }

    /** `new` runs the class's `<clinit>` first. */
    public static int instances(int n) {
        return new Counter(n).value + new Counter(n * 2).value;
    }

    /** `new` of a subclass initializes the superclass first. */
    public static int ordered(int n) {
        Child child = new Child();
        return Parent.order * 100 + child.p + child.c + n;
    }

    /** A `<clinit>` that makes its own class's instance. */
    public static int single(int n) {
        return Singleton.INSTANCE.plus(n);
    }

    /** ExceptionInInitializerError, then NoClassDefFoundError. */
    public static int initFails(int n) {
        return new Failing().v + n;
    }
}
