/*
 * The host's clock under a mod's or a plugin's `System.currentTimeMillis` and `nanoTime`. No
 * class file of it is compiled: its calls are the server's. Kept here as the contract.
 */
package pumpkin.library;

public final class HostClock {
    private HostClock() {}

    /** Milliseconds since the epoch, as `System.currentTimeMillis`. */
    public static native long currentTimeMillis();

    /** A monotonic time in nanoseconds, as `System.nanoTime`. */
    public static native long nanoTime();
}
