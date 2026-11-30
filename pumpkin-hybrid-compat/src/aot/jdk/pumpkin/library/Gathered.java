/*
 * `java.util.stream.Collectors` for a mod's classes (`mixins::collection_calls`): each factory
 * here gives the collection a stream's `collect` fills, as the JDK's collector of that name:
 * `toList`, `toSet`, `toMap` (keys must not repeat), the unmodifiable ones (nor be null) and
 * `joining`. `Stream.collect(collector)` becomes `ListStream.collect(Gathered)`.
 * shortcut: no `groupingBy`, `partitioningBy` or merge functions; add them when a mod uses them.
 * Compiled into `library/` by
 *   javac --release 25 -cp <library out> -d <out> src/aot/jdk/pumpkin/library/Gathered.java
 */
package pumpkin.library;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.function.Function;

public final class Gathered {
    private static final int LIST = 0;
    private static final int SET = 1;
    private static final int MAP = 2;
    private static final int JOIN = 3;

    private final int kind;
    private final boolean unmodifiable;
    private final Function<Object, Object> key;
    private final Function<Object, Object> value;
    private final String separator;

    private Gathered(int kind, boolean unmodifiable, Function<Object, Object> key, Function<Object, Object> value,
            String separator) {
        this.kind = kind;
        this.unmodifiable = unmodifiable;
        this.key = key;
        this.value = value;
        this.separator = separator;
    }

    public static Gathered toList() {
        return new Gathered(LIST, false, null, null, null);
    }

    public static Gathered toUnmodifiableList() {
        return new Gathered(LIST, true, null, null, null);
    }

    public static Gathered toSet() {
        return new Gathered(SET, false, null, null, null);
    }

    public static Gathered toUnmodifiableSet() {
        return new Gathered(SET, true, null, null, null);
    }

    public static Gathered toMap(Function<Object, Object> key, Function<Object, Object> value) {
        return new Gathered(MAP, false, Objects.requireNonNull(key), Objects.requireNonNull(value), null);
    }

    public static Gathered toUnmodifiableMap(Function<Object, Object> key, Function<Object, Object> value) {
        return new Gathered(MAP, true, Objects.requireNonNull(key), Objects.requireNonNull(value), null);
    }

    public static Gathered joining() {
        return new Gathered(JOIN, false, null, null, "");
    }

    public static Gathered joining(CharSequence separator) {
        return new Gathered(JOIN, false, null, null, String.valueOf(separator));
    }

    /** What the stream's elements, in order, make. */
    public Object gather(List<Object> elements) {
        int size = elements.size();
        if (kind == LIST) {
            ArrayList<Object> list = new ArrayList<>();
            for (int i = 0; i < size; i++) {
                Object e = elements.get(i);
                if (unmodifiable && e == null) {
                    throw new NullPointerException();
                }
                list.add(e);
            }
            return unmodifiable ? UnmodifiableList.of(list) : list;
        }
        if (kind == SET) {
            HashSet<Object> set = new HashSet<>();
            for (int i = 0; i < size; i++) {
                Object e = elements.get(i);
                if (unmodifiable && e == null) {
                    throw new NullPointerException();
                }
                set.add(e);
            }
            return unmodifiable ? UnmodifiableSet.of(set) : set;
        }
        if (kind == MAP) {
            HashMap<Object, Object> map = new HashMap<>();
            for (int i = 0; i < size; i++) {
                Object e = elements.get(i);
                Object k = key.apply(e);
                Object v = Objects.requireNonNull(value.apply(e));
                if (unmodifiable && k == null) {
                    throw new NullPointerException();
                }
                if (map.containsKey(k)) {
                    throw new IllegalStateException("Duplicate key " + k + " (attempted merging values "
                        + map.get(k) + " and " + v + ")");
                }
                map.put(k, v);
            }
            return unmodifiable ? UnmodifiableMap.of(map) : map;
        }
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < size; i++) {
            if (i > 0) {
                out.append(separator);
            }
            out.append(String.valueOf(elements.get(i)));
        }
        return out.toString();
    }
}
