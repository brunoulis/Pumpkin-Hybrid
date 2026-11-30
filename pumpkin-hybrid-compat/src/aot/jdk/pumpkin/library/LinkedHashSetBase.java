/*
 * The superclass of a mod's class that extends `java.util.LinkedHashSet`, which the frontend
 * models natively and so cannot extend: a plain set over the library's `AbstractSet`, whose
 * elements a modelled `LinkedHashSet` keeps, in insertion order (`mixins::collection_bases`).
 * shortcut: `instanceof LinkedHashSet` and `HashSet` are false for the mod's objects, and the
 * constructors' capacities are ignored; model them when a mod depends on either.
 * Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/LinkedHashSetBase.java
 */
package pumpkin.library;

import java.util.AbstractSet;
import java.util.Collection;
import java.util.Iterator;
import java.util.LinkedHashSet;

public class LinkedHashSetBase<E> extends AbstractSet<E> {
    private final LinkedHashSet<E> elements = new LinkedHashSet<>();

    public LinkedHashSetBase() {}

    public LinkedHashSetBase(int capacity) {}

    public LinkedHashSetBase(int capacity, float loadFactor) {}

    /** As the JDK's: each element through `add`, which the mod's class may override. */
    public LinkedHashSetBase(Collection<? extends E> c) {
        for (E e : c) {
            add(e);
        }
    }

    public Iterator<E> iterator() {
        return elements.iterator();
    }

    public int size() {
        return elements.size();
    }

    public boolean isEmpty() {
        return elements.isEmpty();
    }

    public boolean contains(Object o) {
        return elements.contains(o);
    }

    public boolean add(E e) {
        return elements.add(e);
    }

    public boolean remove(Object o) {
        return elements.remove(o);
    }

    public void clear() {
        elements.clear();
    }
}
