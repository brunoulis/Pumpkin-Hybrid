/*
 * The general frontend's `java.util.PriorityQueue`: the JDK's binary heap in an array, ordered by
 * the comparator or the elements' natural order, with the JDK's `siftUp` and `siftDown`, so the
 * elements come out and iterate in the JDK's order. `null` is refused as the JDK's. Compiled into
 * `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 * The frontend reads it only for a JAR compiled against the server's classes.
 * shortcut: iterators do not fail fast on a concurrent change and do not remove; model them
 * when a mod relies on either.
 */
package java.util;

public class PriorityQueue<E> extends AbstractCollection<E> implements Queue<E> {
    private Object[] queue;
    private int size;
    private final Comparator<? super E> comparator;

    public PriorityQueue() {
        this(11, null);
    }

    public PriorityQueue(int initialCapacity) {
        this(initialCapacity, null);
    }

    public PriorityQueue(Comparator<? super E> comparator) {
        this(11, comparator);
    }

    public PriorityQueue(int initialCapacity, Comparator<? super E> comparator) {
        if (initialCapacity < 1) {
            throw new IllegalArgumentException();
        }
        this.queue = new Object[initialCapacity];
        this.comparator = comparator;
    }

    public boolean add(E e) {
        return offer(e);
    }

    public boolean offer(E e) {
        if (e == null) {
            throw new NullPointerException();
        }
        if (size >= queue.length) {
            queue = copy(queue, queue.length < 64 ? queue.length * 2 + 2 : queue.length + (queue.length >> 1));
        }
        siftUp(size, e);
        size++;
        return true;
    }

    public boolean addAll(Collection<? extends E> c) {
        if (c == this) {
            throw new IllegalArgumentException();
        }
        boolean modified = false;
        for (E e : c) {
            if (add(e)) {
                modified = true;
            }
        }
        return modified;
    }

    public E remove() {
        E x = poll();
        if (x == null) {
            throw new NoSuchElementException();
        }
        return x;
    }

    public E element() {
        E x = peek();
        if (x == null) {
            throw new NoSuchElementException();
        }
        return x;
    }

    public boolean isEmpty() {
        return size == 0;
    }

    @SuppressWarnings("unchecked")
    public E peek() {
        return (E) queue[0];
    }

    @SuppressWarnings("unchecked")
    public E poll() {
        if (size == 0) {
            return null;
        }
        E result = (E) queue[0];
        int n = --size;
        E x = (E) queue[n];
        queue[n] = null;
        if (n > 0) {
            siftDown(0, x, n);
        }
        return result;
    }

    public int size() {
        return size;
    }

    public void clear() {
        for (int i = 0; i < size; i++) {
            queue[i] = null;
        }
        size = 0;
    }

    public boolean contains(Object o) {
        return indexOf(o) >= 0;
    }

    private int indexOf(Object o) {
        if (o != null) {
            for (int i = 0; i < size; i++) {
                if (o.equals(queue[i])) {
                    return i;
                }
            }
        }
        return -1;
    }

    public Object[] toArray() {
        return copy(queue, size);
    }

    /** As `ArrayDeque`'s: shortcut: a smaller array is unsupported, the library makes none. */
    @SuppressWarnings("unchecked")
    public <T> T[] toArray(T[] a) {
        if (a.length < size) {
            throw new UnsupportedOperationException();
        }
        for (int i = 0; i < size; i++) {
            a[i] = (T) queue[i];
        }
        if (a.length > size) {
            a[size] = null;
        }
        return a;
    }

    private static Object[] copy(Object[] from, int length) {
        Object[] to = new Object[length];
        for (int i = 0; i < Math.min(length, from.length); i++) {
            to[i] = from[i];
        }
        return to;
    }

    public Iterator<E> iterator() {
        return new Iterator<E>() {
            private int cursor;

            public boolean hasNext() {
                return cursor < size;
            }

            @SuppressWarnings("unchecked")
            public E next() {
                if (cursor >= size) {
                    throw new NoSuchElementException();
                }
                return (E) queue[cursor++];
            }
        };
    }

    @SuppressWarnings("unchecked")
    private int compare(Object a, Object b) {
        return comparator != null ? comparator.compare((E) a, (E) b) : ((Comparable<? super E>) a).compareTo((E) b);
    }

    private void siftUp(int k, E x) {
        while (k > 0) {
            int parent = (k - 1) >>> 1;
            Object e = queue[parent];
            if (compare(x, e) >= 0) {
                break;
            }
            queue[k] = e;
            k = parent;
        }
        queue[k] = x;
    }

    private void siftDown(int k, E x, int n) {
        int half = n >>> 1;
        while (k < half) {
            int child = (k << 1) + 1;
            Object c = queue[child];
            int right = child + 1;
            if (right < n && compare(c, queue[right]) > 0) {
                c = queue[child = right];
            }
            if (compare(x, c) <= 0) {
                break;
            }
            queue[k] = c;
            k = child;
        }
        queue[k] = x;
    }
}
