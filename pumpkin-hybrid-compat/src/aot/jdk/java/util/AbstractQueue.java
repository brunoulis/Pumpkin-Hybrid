/*
 * The general frontend's `java.util.AbstractQueue`: the JDK's methods over `offer`, `poll`,
 * `peek` and `size`, without `AbstractCollection`. Compiled into `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 * The frontend reads it only for a JAR compiled against the server's classes, so a JAR queue
 * that extends it is a plain class.
 */
package java.util;

public abstract class AbstractQueue<E> implements Queue<E> {
    protected AbstractQueue() {}

    public boolean add(E e) {
        if (offer(e)) {
            return true;
        }
        throw new IllegalStateException("Queue full");
    }

    public E remove() {
        E x = poll();
        if (x != null) {
            return x;
        }
        throw new NoSuchElementException();
    }

    public E element() {
        E x = peek();
        if (x != null) {
            return x;
        }
        throw new NoSuchElementException();
    }

    public void clear() {
        while (poll() != null) {}
    }

    public boolean isEmpty() {
        return size() == 0;
    }
}
