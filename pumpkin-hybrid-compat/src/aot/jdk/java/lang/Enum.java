/*
 * The general frontend's `java.lang.Enum`: the JDK's state and its methods without
 * reflection, compiled into `Enum.class` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> src/aot/jdk/java/lang/<Name>.java
 * The compiler reads it as a library class, so an enum of a JAR is a plain class.
 */
package java.lang;

public abstract class Enum<E extends Enum<E>> implements Comparable<E> {
    private final String name;
    private final int ordinal;

    protected Enum(String name, int ordinal) {
        this.name = name;
        this.ordinal = ordinal;
    }

    public final String name() { return name; }

    public final int ordinal() { return ordinal; }

    public String toString() { return name; }

    public final boolean equals(Object other) { return this == other; }

    /** shortcut: leaves out the JDK's ClassCastException for two enum types, which only raw
     *  types reach; add `getDeclaringClass` when a compiled method needs it. */
    public final int compareTo(E other) {
        Enum<?> self = this;
        Enum<?> that = other;
        return self.ordinal - that.ordinal;
    }
}
