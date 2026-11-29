/*
 * `Set.of` and `Map.of` for the general frontend: calls to them are rewritten to these, which
 * refuse nulls and duplicates as the JDK does. The JDK iterates them in an order a random salt
 * picks at each start; these keep insertion order.
 * shortcut: they are a `LinkedHashSet` and a `LinkedHashMap`, so a change does not throw
 * `UnsupportedOperationException`; model the immutable views when a method changes one. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/SetsOf.java src/aot/jdk/pumpkin/library/MapsOf.java
 */
package pumpkin.library;

import java.util.LinkedHashSet;
import java.util.Objects;
import java.util.Set;

public final class SetsOf {
    private SetsOf() {}

    private static void add(Set<Object> set, Object element) {
        if (!set.add(Objects.requireNonNull(element))) {
            throw new IllegalArgumentException("duplicate element: " + element);
        }
    }

    public static Set<Object> of() {
        Set<Object> set = new LinkedHashSet<>();
        
        return set;
    }
    public static Set<Object> of(Object a) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a);
        return set;
    }
    public static Set<Object> of(Object a, Object b) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a); add(set, b);
        return set;
    }
    public static Set<Object> of(Object a, Object b, Object c) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a); add(set, b); add(set, c);
        return set;
    }
    public static Set<Object> of(Object a, Object b, Object c, Object d) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a); add(set, b); add(set, c); add(set, d);
        return set;
    }
    public static Set<Object> of(Object a, Object b, Object c, Object d, Object e) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a); add(set, b); add(set, c); add(set, d); add(set, e);
        return set;
    }
    public static Set<Object> of(Object a, Object b, Object c, Object d, Object e, Object f) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a); add(set, b); add(set, c); add(set, d); add(set, e); add(set, f);
        return set;
    }
    public static Set<Object> of(Object a, Object b, Object c, Object d, Object e, Object f, Object g) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a); add(set, b); add(set, c); add(set, d); add(set, e); add(set, f); add(set, g);
        return set;
    }
    public static Set<Object> of(Object a, Object b, Object c, Object d, Object e, Object f, Object g, Object h) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a); add(set, b); add(set, c); add(set, d); add(set, e); add(set, f); add(set, g); add(set, h);
        return set;
    }
    public static Set<Object> of(Object a, Object b, Object c, Object d, Object e, Object f, Object g, Object h, Object i) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a); add(set, b); add(set, c); add(set, d); add(set, e); add(set, f); add(set, g); add(set, h); add(set, i);
        return set;
    }
    public static Set<Object> of(Object a, Object b, Object c, Object d, Object e, Object f, Object g, Object h, Object i, Object j) {
        Set<Object> set = new LinkedHashSet<>();
        add(set, a); add(set, b); add(set, c); add(set, d); add(set, e); add(set, f); add(set, g); add(set, h); add(set, i); add(set, j);
        return set;
    }
    public static Set<Object> of(Object[] elements) {
        Set<Object> set = new LinkedHashSet<>();
        for (Object element : elements) {
            add(set, element);
        }
        return set;
    }
}
