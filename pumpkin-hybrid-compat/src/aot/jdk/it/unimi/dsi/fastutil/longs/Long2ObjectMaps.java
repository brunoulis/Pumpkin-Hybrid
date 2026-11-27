/* fastutil's `Long2ObjectMaps.fastIterator` over the model's table: see `Long2ObjectMap`. */
package it.unimi.dsi.fastutil.longs;

import it.unimi.dsi.fastutil.objects.ObjectIterator;

public final class Long2ObjectMaps {
    private Long2ObjectMaps() {}

    public static <V> ObjectIterator<Long2ObjectMap.Entry<V>> fastIterator(Long2ObjectMap<V> map) {
        return new Entries<>((Long2ObjectOpenHashMap<V>) map);
    }

    /** The table's entries from the last slot down, as fastutil's iterator walks them. */
    static final class Entries<V> implements ObjectIterator<Long2ObjectMap.Entry<V>> {
        final Long2ObjectOpenHashMap<V> map;
        int pos;

        Entries(Long2ObjectOpenHashMap<V> map) {
            this.map = map;
            this.pos = map.used.length;
            advance();
        }

        void advance() {
            do {
                pos--;
            } while (pos >= 0 && !map.used[pos]);
        }

        public boolean hasNext() {
            return pos >= 0;
        }

        @SuppressWarnings("unchecked")
        public Long2ObjectMap.Entry<V> next() {
            if (pos < 0) {
                throw new java.util.NoSuchElementException();
            }
            Long2ObjectMap.Entry<V> entry =
                    new Long2ObjectOpenHashMap.Entry<>(map.key[pos], (V) map.value[pos]);
            advance();
            return entry;
        }
    }
}
