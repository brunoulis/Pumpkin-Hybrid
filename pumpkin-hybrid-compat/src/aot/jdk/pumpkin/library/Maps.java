/*
 * `Map.putAll` for the frontend's maps: the JDK's, every entry of the other map in its order
 * put into this one. A call to `putAll` on a map becomes a call to this method.
 */
package pumpkin.library;

import java.util.Map;
import java.util.Objects;

public final class Maps {
    private Maps() {}

    public static void putAll(Map<Object, Object> map, Map<?, ?> other) {
        Objects.requireNonNull(map);
        for (Map.Entry<?, ?> entry : other.entrySet()) {
            map.put(entry.getKey(), entry.getValue());
        }
    }
}
