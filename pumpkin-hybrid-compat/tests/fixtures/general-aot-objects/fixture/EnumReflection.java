package fixture;

/** `getDeclaringClass` and `getEnumConstants`, with a constant that has its own body. */
public final class EnumReflection {
    private EnumReflection() {}

    enum Shape {
        SQUARE,
        CIRCLE {
            @Override
            int sides() {
                return 0;
            }
        },
        TRIANGLE;

        int sides() {
            return ordinal() == 0 ? 4 : 3;
        }
    }

    public static int constants(int which) {
        Shape shape = Shape.values()[Math.floorMod(which, 3)];
        Shape[] all = shape.getDeclaringClass().getEnumConstants();
        return all.length * 100 + all[Math.floorMod(which + 1, 3)].ordinal() * 10 + shape.sides();
    }

    public static int declaring(int which) {
        Shape shape = Shape.values()[Math.floorMod(which, 3)];
        return (shape.getDeclaringClass() == Shape.class ? 1 : 0) + (shape.getClass() == Shape.class ? 2 : 0);
    }

    /** As a configuration reads them, through `Enum[]`. */
    public static int widened(int which) {
        Shape shape = Shape.values()[Math.floorMod(which, 3)];
        Enum<?>[] all = (Enum<?>[]) shape.getDeclaringClass().getEnumConstants();
        return all.length * 10 + all[Math.floorMod(which, 3)].ordinal();
    }

    public static int notEnum(int which) {
        return String.class.getEnumConstants() == null ? 1 : 0;
    }
}
