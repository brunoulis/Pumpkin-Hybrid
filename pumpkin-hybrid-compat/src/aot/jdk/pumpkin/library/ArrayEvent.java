/*
 * Fabric API's `EventFactory.createArrayBacked` for an event a mod defines itself: calls to it, and
 * to `Event.register`/`invoker` in the mod's classes, are rewritten to these. An event of Fabric
 * API's own (a server object) still goes to the server. The invoker is rebuilt on each register,
 * as Fabric's `ArrayBackedEvent` does.
 * shortcut: the listener array is an `Object[]`, not one of the event's type, and phases are not
 * kept; model them when a mod's invoker factory reads the array's class or registers by phase.
 * Compiled into `library/`, against a stub of Fabric's `Event`, by
 *   javac --release 25 -cp src/aot/jdk/stubs -d <out> src/aot/jdk/pumpkin/library/ArrayEvent.java
 */
package pumpkin.library;

import java.util.ArrayList;
import java.util.function.Function;
import net.fabricmc.fabric.api.event.Event;

public final class ArrayEvent {
    private final Function<Object[], Object> factory;
    private final ArrayList<Object> listeners = new ArrayList<>();
    private Object invoker;

    private ArrayEvent(Function<Object[], Object> factory, Object invoker) {
        this.factory = factory;
        this.invoker = invoker;
    }

    public static Object create(Object type, Function<Object[], Object> factory) {
        return new ArrayEvent(factory, factory.apply(new Object[0]));
    }

    public static Object create(Object type, Object empty, Function<Object[], Object> factory) {
        return new ArrayEvent(factory, empty);
    }

    @SuppressWarnings("unchecked")
    public static void register(Object event, Object listener) {
        if (event instanceof ArrayEvent own) {
            if (listener == null) {
                throw new NullPointerException("Tried to register a null callback!");
            }
            own.listeners.add(listener);
            Object[] array = new Object[own.listeners.size()];
            for (int i = 0; i < array.length; i++) {
                array[i] = own.listeners.get(i);
            }
            own.invoker = own.factory.apply(array);
        } else {
            ((Event<Object>) event).register(listener);
        }
    }

    @SuppressWarnings("unchecked")
    public static Object invoker(Object event) {
        if (event instanceof ArrayEvent own) {
            return own.invoker;
        }
        return ((Event<Object>) event).invoker();
    }
}
