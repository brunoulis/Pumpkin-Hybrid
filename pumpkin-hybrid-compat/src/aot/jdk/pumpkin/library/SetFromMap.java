/*
 * `Collections.newSetFromMap`: a set whose elements are the keys of the map it was given, as
 * the JDK's. A call to `newSetFromMap` becomes `new SetFromMap(map)`; the methods a set built
 * that way does not use report unsupported.
 */
package pumpkin.library;

import java.util.Collection;
import java.util.Iterator;
import java.util.Map;
import java.util.Set;

public final class SetFromMap<E> implements Set<E> {
    private final Map<E, Boolean> map;

    private SetFromMap(Map<E, Boolean> map) {
        this.map = map;
    }

    /** `ConcurrentHashMap.newKeySet()`, as the frontend's maps are: a `HashSet`. */
    public static <E> Set<E> newKeySet() {
        return new java.util.HashSet<>();
    }

    public static <E> Set<E> of(Map<E, Boolean> map) {
        if (!map.isEmpty()) {
            throw new IllegalArgumentException("Map is non-empty");
        }
        return new SetFromMap<>(map);
    }

    public boolean add(E e) { return map.put(e, Boolean.valueOf(true)) == null; }
    public boolean contains(Object o) { return map.containsKey(o); }
    public boolean remove(Object o) { return map.remove(o) != null; }
    public int size() { return map.size(); }
    public boolean isEmpty() { return map.isEmpty(); }
    public void clear() { map.clear(); }
    public Iterator<E> iterator() { return map.keySet().iterator(); }

    public boolean addAll(Collection<? extends E> c) {
        boolean modified = false;
        for (E e : c) {
            if (add(e)) {
                modified = true;
            }
        }
        return modified;
    }

    public boolean containsAll(Collection<?> c) { throw new UnsupportedOperationException(); }
    public boolean removeAll(Collection<?> c) { throw new UnsupportedOperationException(); }
    public boolean retainAll(Collection<?> c) { throw new UnsupportedOperationException(); }
    public Object[] toArray() { throw new UnsupportedOperationException(); }
    public <T> T[] toArray(T[] a) { throw new UnsupportedOperationException(); }
}
