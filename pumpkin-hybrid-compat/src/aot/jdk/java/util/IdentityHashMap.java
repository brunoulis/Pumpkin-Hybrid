/*
 * The general frontend's `java.util.IdentityHashMap`: keys and values compared with `==`, in
 * arrays searched in order. Iteration has no JDK order to follow (the JDK's follows identity
 * hashes), and the views report unsupported. Compiled into `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 */
package java.util;

public class IdentityHashMap<K, V> implements Map<K, V> {
    private Object[] keys = new Object[8];
    private Object[] values = new Object[8];
    private int size;

    public IdentityHashMap() {}

    private int indexOf(Object key) {
        for (int i = 0; i < size; i++) {
            if (keys[i] == key) {
                return i;
            }
        }
        return -1;
    }

    public int size() { return size; }
    public boolean isEmpty() { return size == 0; }
    public boolean containsKey(Object key) { return indexOf(key) >= 0; }

    public boolean containsValue(Object value) {
        for (int i = 0; i < size; i++) {
            if (values[i] == value) {
                return true;
            }
        }
        return false;
    }

    @SuppressWarnings("unchecked")
    public V get(Object key) {
        int i = indexOf(key);
        return i < 0 ? null : (V) values[i];
    }

    @SuppressWarnings("unchecked")
    public V put(K key, V value) {
        int i = indexOf(key);
        if (i >= 0) {
            V old = (V) values[i];
            values[i] = value;
            return old;
        }
        if (size == keys.length) {
            Object[] moreKeys = new Object[size * 2], moreValues = new Object[size * 2];
            for (int j = 0; j < size; j++) {
                moreKeys[j] = keys[j];
                moreValues[j] = values[j];
            }
            keys = moreKeys;
            values = moreValues;
        }
        keys[size] = key;
        values[size++] = value;
        return null;
    }

    @SuppressWarnings("unchecked")
    public V remove(Object key) {
        int i = indexOf(key);
        if (i < 0) {
            return null;
        }
        V old = (V) values[i];
        for (int j = i + 1; j < size; j++) {
            keys[j - 1] = keys[j];
            values[j - 1] = values[j];
        }
        size--;
        keys[size] = null;
        values[size] = null;
        return old;
    }

    public void putAll(Map<? extends K, ? extends V> m) {
        for (Map.Entry<? extends K, ? extends V> e : m.entrySet()) {
            put(e.getKey(), e.getValue());
        }
    }

    public void clear() {
        for (int i = 0; i < size; i++) {
            keys[i] = null;
            values[i] = null;
        }
        size = 0;
    }

    // shortcut: no views; add them when a mod iterates an identity map.
    public Set<K> keySet() { throw new UnsupportedOperationException(); }
    public Collection<V> values() { throw new UnsupportedOperationException(); }
    public Set<Map.Entry<K, V>> entrySet() { throw new UnsupportedOperationException(); }
}
