/*
 * The general frontend's `java.util.ArrayDeque`: the JDK's circular array, its elements from
 * `head` on, `null` refused as the JDK's. Compiled into `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 * The frontend reads it only for a JAR compiled against the server's classes.
 * shortcut: iterators do not fail fast on a concurrent change; model it when a mod relies on
 * that exception.
 */
package java.util;

public class ArrayDeque<E> extends AbstractCollection<E> implements Deque<E> {
    private Object[] elements;
    private int head;
    private int size;

    public ArrayDeque() {
        elements = new Object[16];
    }

    public ArrayDeque(int numElements) {
        elements = new Object[Math.max(1, numElements)];
    }

    public ArrayDeque(Collection<? extends E> c) {
        elements = new Object[Math.max(16, c.size() + 1)];
        for (E e : c) {
            addLast(e);
        }
    }

    private void grow() {
        Object[] bigger = new Object[elements.length * 2];
        for (int i = 0; i < size; i++) {
            bigger[i] = elements[(head + i) % elements.length];
        }
        elements = bigger;
        head = 0;
    }

    @SuppressWarnings("unchecked")
    private E at(int i) {
        return (E) elements[(head + i) % elements.length];
    }

    public void addFirst(E e) {
        if (e == null) {
            throw new NullPointerException();
        }
        if (size == elements.length) {
            grow();
        }
        head = (head - 1 + elements.length) % elements.length;
        elements[head] = e;
        size++;
    }

    public void addLast(E e) {
        if (e == null) {
            throw new NullPointerException();
        }
        if (size == elements.length) {
            grow();
        }
        elements[(head + size) % elements.length] = e;
        size++;
    }

    public boolean offerFirst(E e) {
        addFirst(e);
        return true;
    }

    public boolean offerLast(E e) {
        addLast(e);
        return true;
    }

    public E pollFirst() {
        if (size == 0) {
            return null;
        }
        E e = at(0);
        elements[head] = null;
        head = (head + 1) % elements.length;
        size--;
        return e;
    }

    public E pollLast() {
        if (size == 0) {
            return null;
        }
        int last = (head + size - 1) % elements.length;
        @SuppressWarnings("unchecked")
        E e = (E) elements[last];
        elements[last] = null;
        size--;
        return e;
    }

    public E removeFirst() {
        E e = pollFirst();
        if (e == null) {
            throw new NoSuchElementException();
        }
        return e;
    }

    public E removeLast() {
        E e = pollLast();
        if (e == null) {
            throw new NoSuchElementException();
        }
        return e;
    }

    public E peekFirst() {
        return size == 0 ? null : at(0);
    }

    public E peekLast() {
        return size == 0 ? null : at(size - 1);
    }

    public E getFirst() {
        if (size == 0) {
            throw new NoSuchElementException();
        }
        return at(0);
    }

    public E getLast() {
        if (size == 0) {
            throw new NoSuchElementException();
        }
        return at(size - 1);
    }

    /** Removes the element at `i`, shifting the later ones down. */
    private void removeAt(int i) {
        for (int j = i; j < size - 1; j++) {
            elements[(head + j) % elements.length] = elements[(head + j + 1) % elements.length];
        }
        elements[(head + size - 1) % elements.length] = null;
        size--;
    }

    public boolean removeFirstOccurrence(Object o) {
        if (o != null) {
            for (int i = 0; i < size; i++) {
                if (o.equals(at(i))) {
                    removeAt(i);
                    return true;
                }
            }
        }
        return false;
    }

    public boolean removeLastOccurrence(Object o) {
        if (o != null) {
            for (int i = size - 1; i >= 0; i--) {
                if (o.equals(at(i))) {
                    removeAt(i);
                    return true;
                }
            }
        }
        return false;
    }

    public boolean add(E e) {
        addLast(e);
        return true;
    }

    public boolean offer(E e) {
        return offerLast(e);
    }

    public E remove() {
        return removeFirst();
    }

    public E poll() {
        return pollFirst();
    }

    public E element() {
        return getFirst();
    }

    public E peek() {
        return peekFirst();
    }

    public void push(E e) {
        addFirst(e);
    }

    public E pop() {
        return removeFirst();
    }

    public boolean remove(Object o) {
        return removeFirstOccurrence(o);
    }

    public boolean contains(Object o) {
        if (o != null) {
            for (int i = 0; i < size; i++) {
                if (o.equals(at(i))) {
                    return true;
                }
            }
        }
        return false;
    }

    public int size() {
        return size;
    }

    public boolean isEmpty() {
        return size == 0;
    }

    public void clear() {
        for (int i = 0; i < size; i++) {
            elements[(head + i) % elements.length] = null;
        }
        head = 0;
        size = 0;
    }

    /** As the JDK's into an array with room; the library's `AbstractCollection` has no typed
     *  `toArray`. shortcut: a smaller array is unsupported, since the library makes no array
     *  of another's type; model it when a mod passes one. */
    @SuppressWarnings("unchecked")
    public <T> T[] toArray(T[] a) {
        if (a.length < size) {
            throw new UnsupportedOperationException();
        }
        T[] out = a;
        for (int i = 0; i < size; i++) {
            out[i] = (T) at(i);
        }
        if (out.length > size) {
            out[size] = null;
        }
        return out;
    }

    public Iterator<E> iterator() {
        return new Iterator<E>() {
            private int next;
            private int last = -1;

            public boolean hasNext() {
                return next < size;
            }

            public E next() {
                if (next >= size) {
                    throw new NoSuchElementException();
                }
                last = next;
                return at(next++);
            }

            public void remove() {
                if (last < 0) {
                    throw new IllegalStateException();
                }
                removeAt(last);
                next = last;
                last = -1;
            }
        };
    }

    public Iterator<E> descendingIterator() {
        return new Iterator<E>() {
            private int next = size - 1;

            public boolean hasNext() {
                return next >= 0;
            }

            public E next() {
                if (next < 0) {
                    throw new NoSuchElementException();
                }
                return at(next--);
            }
        };
    }
}
