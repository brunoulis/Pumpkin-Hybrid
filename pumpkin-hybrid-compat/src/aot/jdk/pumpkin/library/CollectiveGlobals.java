/*
 * Collective's `GlobalVariables.random` for the module: one `java.util.Random` its mods share, as
 * Collective's static is, which the compiler reads in place of the host's class.
 * Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/CollectiveGlobals.java
 */
package pumpkin.library;

public final class CollectiveGlobals {
    private CollectiveGlobals() {}

    public static java.util.Random random = new java.util.Random();
}
