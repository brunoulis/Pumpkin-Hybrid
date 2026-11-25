package fixture;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

public final class Classes {
    static class Shape {
        final int size;
        Shape(int size) { this.size = size; }
        @Override
        public boolean equals(Object other) {
            return other != null && getClass() == other.getClass() && ((Shape) other).size == size;
        }
        @Override
        public int hashCode() { return size; }
    }

    static final class Square extends Shape {
        Square(int size) { super(size); }
    }

    private static Shape shape(int n) { return (n & 1) == 0 ? new Shape(n >> 1) : new Square(n >> 1); }

    /** `getClass() == other.getClass()` in `equals`. */
    public static int sameClass(int n) {
        return (shape(n).equals(shape(n >> 2)) ? 1 : 0) + (shape(n).equals(shape(n)) ? 2 : 0);
    }

    public static int classNames(int n) {
        return (shape(n).getClass().getName() + "/" + Classes.class.getName()).hashCode();
    }

    public static int simpleNames(int n) {
        return (shape(n).getClass().getSimpleName() + Classes.class.getSimpleName()).hashCode();
    }

    /** Class literals are the objects `getClass` returns. */
    public static int literalClasses(int n) {
        Object value = (n & 1) == 0 ? "s" + n : Integer.valueOf(n);
        return (value.getClass() == String.class ? 1 : 0) + (value.getClass() == Integer.class ? 2 : 0)
            + (Square.class == shape(n).getClass() ? 4 : 0);
    }

    public static int jdkClassNames(int n) {
        Object value = switch (n & 3) {
            case 0 -> new ArrayList<Integer>();
            case 1 -> List.of(n);
            case 2 -> Arrays.asList(n, n);
            default -> new StringBuilder();
        };
        return (value.getClass().getName() + value.getClass().getSimpleName()).hashCode();
    }

    public static int anonymousName(int n) {
        Object value = new Object() {
            @Override
            public String toString() { return "x"; }
        };
        return value.getClass().getSimpleName().length() + n;
    }

    /** Throws NullPointerException. */
    public static int nullClass(int n) {
        Object value = (n & 1) == 0 ? "a" : null;
        return value.getClass().getName().length();
    }
}
