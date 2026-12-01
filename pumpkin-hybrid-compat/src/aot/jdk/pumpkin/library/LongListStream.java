/* The `LongStream` of `ListStream.mapToLong`. */
package pumpkin.library;

public final class LongListStream {
    private final long[] values;

    LongListStream(long[] values) {
        this.values = values;
    }

    /** `LongStream.sum`: in `long`, overflowing as `Long::sum`. */
    public long sum() {
        long total = 0;
        for (long value : values) {
            total += value;
        }
        return total;
    }

    public long count() {
        return values.length;
    }
}
