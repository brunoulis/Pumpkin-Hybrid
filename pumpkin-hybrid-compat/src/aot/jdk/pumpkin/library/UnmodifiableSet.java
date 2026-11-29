/*
 * `Collections.unmodifiableSet` for a mod's classes, as the JDK's view: reads go to the list,
 * so it shows the list's later changes, and changes throw `UnsupportedOperationException`. A
 * call to `unmodifiableSet` becomes `UnmodifiableSet.of`. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/UnmodifiableSet.java
 */
package pumpkin.library;

import java.util.Collection;
import java.util.Iterator;
import java.util.Set;

import java.util.Objects;

public final class UnmodifiableSet<E> implements Set<E> {
    private final Set<? extends E> list;

    private UnmodifiableSet(Set<? extends E> list) {
        this.list = list;
    }

    @SuppressWarnings("unchecked")
    public static <T> Set<T> of(Set<? extends T> list) {
        if (list instanceof UnmodifiableSet<?>) {
            return (Set<T>) list;
        }
        return new UnmodifiableSet<>(Objects.requireNonNull(list));
    }

    public int size() { return list.size(); }
    public boolean isEmpty() { return list.isEmpty(); }
    public boolean contains(Object o) { return list.contains(o); }
    public boolean containsAll(Collection<?> c) { return list.containsAll(c); }
    public Object[] toArray() { return list.toArray(); }
    public <T> T[] toArray(T[] a) { return list.toArray(a); }
    public boolean equals(Object o) { return o == this || list.equals(o); }
    public int hashCode() { return list.hashCode(); }
    public String toString() { return list.toString(); }

    public Iterator<E> iterator() {
        Iterator<? extends E> it = list.iterator();
        return new Iterator<E>() {
            public boolean hasNext() { return it.hasNext(); }
            public E next() { return it.next(); }
            public void remove() { throw new UnsupportedOperationException(); }
        };
    }


    public boolean add(E e) { throw new UnsupportedOperationException(); }
    public boolean remove(Object o) { throw new UnsupportedOperationException(); }
    public boolean addAll(Collection<? extends E> c) { throw new UnsupportedOperationException(); }
    public boolean removeAll(Collection<?> c) { throw new UnsupportedOperationException(); }
    public boolean retainAll(Collection<?> c) { throw new UnsupportedOperationException(); }
    public void clear() { throw new UnsupportedOperationException(); }
}
