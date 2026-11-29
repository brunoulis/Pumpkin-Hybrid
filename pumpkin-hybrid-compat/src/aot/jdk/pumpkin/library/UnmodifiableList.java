/*
 * `Collections.unmodifiableList` for a mod's classes, as the JDK's view: reads go to the list,
 * so it shows the list's later changes, and changes throw `UnsupportedOperationException`. A
 * call to `unmodifiableList` becomes `UnmodifiableList.of`. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/UnmodifiableList.java
 */
package pumpkin.library;

import java.util.Collection;
import java.util.Iterator;
import java.util.List;
import java.util.ListIterator;
import java.util.Objects;

public final class UnmodifiableList<E> implements List<E> {
    private final List<? extends E> list;

    private UnmodifiableList(List<? extends E> list) {
        this.list = list;
    }

    @SuppressWarnings("unchecked")
    public static <T> List<T> of(List<? extends T> list) {
        if (list instanceof UnmodifiableList<?>) {
            return (List<T>) list;
        }
        return new UnmodifiableList<>(Objects.requireNonNull(list));
    }

    public int size() { return list.size(); }
    public boolean isEmpty() { return list.isEmpty(); }
    public boolean contains(Object o) { return list.contains(o); }
    public boolean containsAll(Collection<?> c) { return list.containsAll(c); }
    public E get(int index) { return list.get(index); }
    public int indexOf(Object o) { return list.indexOf(o); }
    public int lastIndexOf(Object o) { return list.lastIndexOf(o); }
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

    public ListIterator<E> listIterator() { return listIterator(0); }

    @SuppressWarnings("unchecked")
    public ListIterator<E> listIterator(int index) {
        ListIterator<? extends E> it = list.listIterator(index);
        return new ListIterator<E>() {
            public boolean hasNext() { return it.hasNext(); }
            public E next() { return it.next(); }
            public boolean hasPrevious() { return it.hasPrevious(); }
            public E previous() { return it.previous(); }
            public int nextIndex() { return it.nextIndex(); }
            public int previousIndex() { return it.previousIndex(); }
            public void remove() { throw new UnsupportedOperationException(); }
            public void set(E e) { throw new UnsupportedOperationException(); }
            public void add(E e) { throw new UnsupportedOperationException(); }
        };
    }

    public List<E> subList(int fromIndex, int toIndex) { return of(list.subList(fromIndex, toIndex)); }

    public boolean add(E e) { throw new UnsupportedOperationException(); }
    public boolean remove(Object o) { throw new UnsupportedOperationException(); }
    public boolean addAll(Collection<? extends E> c) { throw new UnsupportedOperationException(); }
    public boolean addAll(int index, Collection<? extends E> c) { throw new UnsupportedOperationException(); }
    public boolean removeAll(Collection<?> c) { throw new UnsupportedOperationException(); }
    public boolean retainAll(Collection<?> c) { throw new UnsupportedOperationException(); }
    public void clear() { throw new UnsupportedOperationException(); }
    public E set(int index, E element) { throw new UnsupportedOperationException(); }
    public void add(int index, E element) { throw new UnsupportedOperationException(); }
    public E remove(int index) { throw new UnsupportedOperationException(); }
}
