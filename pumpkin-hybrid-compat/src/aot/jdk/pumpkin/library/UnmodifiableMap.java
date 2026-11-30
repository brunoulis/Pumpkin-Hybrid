/*
 * `Collections.unmodifiableMap` for a mod's classes, as the JDK's view: reads go to the map, so
 * it shows the map's later changes, and changes throw `UnsupportedOperationException`. A call to
 * `unmodifiableMap` becomes `UnmodifiableMap.of`. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/UnmodifiableMap.java
 */
package pumpkin.library;

import java.util.Collection;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.function.BiConsumer;

public final class UnmodifiableMap<K, V> implements Map<K, V> {
    private final Map<? extends K, ? extends V> map;

    private UnmodifiableMap(Map<? extends K, ? extends V> map) {
        this.map = map;
    }

    @SuppressWarnings("unchecked")
    public static <K, V> Map<K, V> of(Map<? extends K, ? extends V> map) {
        if (map instanceof UnmodifiableMap<?, ?>) {
            return (Map<K, V>) map;
        }
        return new UnmodifiableMap<>(Objects.requireNonNull(map));
    }

    public int size() { return map.size(); }
    public boolean isEmpty() { return map.isEmpty(); }
    public boolean containsKey(Object key) { return map.containsKey(key); }
    public boolean containsValue(Object value) { return map.containsValue(value); }
    public V get(Object key) { return map.get(key); }
    public boolean equals(Object o) { return o == this || map.equals(o); }
    public int hashCode() { return map.hashCode(); }
    public String toString() { return map.toString(); }

    @SuppressWarnings("unchecked")
    public V getOrDefault(Object key, V defaultValue) {
        return map.containsKey(key) ? map.get(key) : defaultValue;
    }

    @SuppressWarnings("unchecked")
    public Set<K> keySet() { return UnmodifiableSet.of((Set<K>) map.keySet()); }

    // shortcut: entries still allow setValue, unlike the JDK's view; upgrade when a mod writes through one.
    @SuppressWarnings("unchecked")
    public Set<Map.Entry<K, V>> entrySet() {
        return UnmodifiableSet.of((Set<Map.Entry<K, V>>) (Set<?>) map.entrySet());
    }

    // shortcut: the values view is the map's own, so its removals are not refused; upgrade when a mod removes through it.
    @SuppressWarnings("unchecked")
    public Collection<V> values() { return (Collection<V>) map.values(); }

    public void forEach(BiConsumer<? super K, ? super V> action) {
        for (Map.Entry<? extends K, ? extends V> entry : map.entrySet()) {
            action.accept(entry.getKey(), entry.getValue());
        }
    }

    public V put(K key, V value) { throw new UnsupportedOperationException(); }
    public V remove(Object key) { throw new UnsupportedOperationException(); }
    public void putAll(Map<? extends K, ? extends V> m) { throw new UnsupportedOperationException(); }
    public void clear() { throw new UnsupportedOperationException(); }
}
