package fixture;

/**
 * JLS 12.4.2: a class's initialization initializes its superclass, then its superinterfaces that
 * declare a default method. Each method has its own classes, so the oracle's single JVM and the
 * module's process per method agree whatever else ran before.
 */
public final class InterfaceInit {
    private InterfaceInit() {}

    static int log;

    static int note(int step) {
        log = log * 10 + step;
        return step;
    }

    interface WithDefault {
        int MARK = note(1);

        default int value() {
            return MARK * 100 + 7;
        }
    }

    interface Inner extends WithDefault {
        int INNER = note(2);

        default int inner() {
            return INNER;
        }
    }

    /** No default method: initializing a class that implements it leaves it alone. */
    interface Abstract {
        int SKIPPED = note(9);

        int get();
    }

    static class Parent {
        static final int PARENT = note(3);
    }

    static final class Child extends Parent implements Inner, Abstract {
        static final int CHILD = note(4);

        @Override
        public int get() {
            return 5;
        }
    }

    /** The order the initializers run in, then the defaults' values. */
    public static long order() {
        log = 0;
        Child child = new Child();
        long seen = log;
        return seen * 100000 + child.value() * 10 + child.inner();
    }

    static class OtherParent {
        static final int PARENT = note(6);
    }

    static final class Plain extends OtherParent {
        static final int PLAIN = note(5);
    }

    /** Without interfaces, from a static read: the superclass, then the class. */
    public static long plainOrder() {
        log = 0;
        int value = Plain.PLAIN;
        return log * 10 + value;
    }
}
