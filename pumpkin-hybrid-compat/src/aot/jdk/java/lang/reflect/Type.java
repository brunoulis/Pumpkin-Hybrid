/*
 * The general frontend's `java.lang.reflect.Type`, which a mod keeps from Gson's `TypeToken`
 * (see `com.google.gson.reflect.TypeToken`) and hands back to `Gson.fromJson`. Compiled into
 * `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 */
package java.lang.reflect;

public interface Type {
    default String getTypeName() {
        return toString();
    }
}
