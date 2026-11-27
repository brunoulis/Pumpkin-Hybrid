/*
 * A sequential stream over a collection, for the chains the frontend runs: `stream()` of a
 * collection becomes `ListStream.of(c)` and `Stream`'s and `IntStream`'s calls become calls to
 * these classes. Only `mapToInt` and `sum` are here; any other call reports unsupported.
 */
package pumpkin.library;

import java.util.ArrayList;
import java.util.Collection;
import java.util.function.ToIntFunction;

public final class ListStream {
    private final ArrayList<Object> elements = new ArrayList<>();

    private ListStream() {}

    public static ListStream of(Collection<?> c) {
        ListStream stream = new ListStream();
        for (Object e : c) {
            stream.elements.add(e);
        }
        return stream;
    }

    public IntListStream mapToInt(ToIntFunction<Object> mapper) {
        int[] values = new int[elements.size()];
        for (int i = 0; i < values.length; i++) {
            values[i] = mapper.applyAsInt(elements.get(i));
        }
        return new IntListStream(values);
    }
}
