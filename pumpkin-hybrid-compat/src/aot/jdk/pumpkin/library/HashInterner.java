/*
 * Guava's weak and strong interners for the general frontend: calls to
 * `Interners.newWeakInterner` and `newStrongInterner` are rewritten to `create`. Within one call
 * nothing collects a weak entry, so both keep the first equal instance, as Guava's do. Compiled
 * into `library/` against Guava by
 *   javac --release 25 -cp <guava.jar> -d <out> src/aot/jdk/pumpkin/library/HashInterner.java
 */
package pumpkin.library;

import com.google.common.collect.Interner;
import java.util.HashMap;
import java.util.Map;
import java.util.Objects;

public final class HashInterner<E> implements Interner<E> {
    private final Map<E, E> seen = new HashMap<>();

    private HashInterner() {}

    public static <E> Interner<E> create() {
        return new HashInterner<>();
    }

    @Override
    public E intern(E sample) {
        E found = seen.putIfAbsent(Objects.requireNonNull(sample), sample);
        return found == null ? sample : found;
    }
}
