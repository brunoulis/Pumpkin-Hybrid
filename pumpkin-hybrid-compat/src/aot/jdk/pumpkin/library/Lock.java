/*
 * What `new Object()` makes for the general frontend: an object with only its identity, as a
 * lock or a sentinel uses it. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/Lock.java
 */
package pumpkin.library;

public final class Lock {
    public Lock() {}
}
