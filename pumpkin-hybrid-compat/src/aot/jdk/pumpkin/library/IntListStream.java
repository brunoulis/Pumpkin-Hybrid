/* The `IntStream` of `ListStream.mapToInt`. */
package pumpkin.library;

public final class IntListStream {
    private final int[] values;

    IntListStream(int[] values) {
        this.values = values;
    }

    /** `IntStream.sum`: in `int`, overflowing as `Integer::sum`. */
    public int sum() {
        int total = 0;
        for (int value : values) {
            total += value;
        }
        return total;
    }
}
