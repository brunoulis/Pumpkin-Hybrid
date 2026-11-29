/*
 * The general frontend's `java.time.Duration`: seconds and nanoseconds with the JDK's
 * arithmetic, for the factories and conversions Minecraft's own classes use. Compiled into
 * `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 */
package java.time;

public final class Duration {
    private static final Duration ZERO = new Duration(0, 0);

    private final long seconds;
    private final int nanos;

    private Duration(long seconds, int nanos) {
        this.seconds = seconds;
        this.nanos = nanos;
    }

    private static Duration create(long seconds, int nanos) {
        return (seconds | nanos) == 0 ? ZERO : new Duration(seconds, nanos);
    }

    public static Duration ofSeconds(long seconds) {
        return create(seconds, 0);
    }

    public static Duration ofMillis(long millis) {
        long seconds = millis / 1000;
        int mos = (int) (millis % 1000);
        if (mos < 0) {
            mos += 1000;
            seconds--;
        }
        return create(seconds, mos * 1_000_000);
    }

    public static Duration ofMinutes(long minutes) {
        return create(Math.multiplyExact(minutes, 60L), 0);
    }

    public long getSeconds() {
        return seconds;
    }

    public long toSeconds() {
        return seconds;
    }

    public long toMillis() {
        long tempSeconds = seconds;
        long tempNanos = nanos;
        if (tempSeconds < 0) {
            tempSeconds = tempSeconds + 1;
            tempNanos = tempNanos - 1_000_000_000L;
        }
        long millis = Math.multiplyExact(tempSeconds, 1000L);
        return Math.addExact(millis, tempNanos / 1_000_000);
    }

    public long toNanos() {
        long tempSeconds = seconds;
        long tempNanos = nanos;
        if (tempSeconds < 0) {
            tempSeconds = tempSeconds + 1;
            tempNanos = tempNanos - 1_000_000_000L;
        }
        long totalNanos = Math.multiplyExact(tempSeconds, 1_000_000_000L);
        return Math.addExact(totalNanos, tempNanos);
    }
}
