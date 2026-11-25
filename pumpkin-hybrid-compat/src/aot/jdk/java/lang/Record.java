/*
 * The general frontend's `java.lang.Record`: only the constructor, since every record defines
 * its own `toString`, `hashCode` and `equals`. Compiled into `Record.class` as `Enum.java` is.
 */
package java.lang;

public abstract class Record {
    protected Record() {}
}
