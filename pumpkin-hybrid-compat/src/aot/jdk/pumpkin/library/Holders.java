/*
 * `HolderSet.stream()` and `Registry.registryKeySet()` for a mod's classes: the server's holder
 * set, read through its `size` and `get`, as the module's stream, and a registry's keys, which
 * the server lists, as the module's set. Calls to them become `stream` and `keySet`, and an
 * entity's `entityTags()` becomes `entityTags`.
 * Compiled into `library/`, against a stub of Minecraft's `HolderSet`, by
 *   javac --release 25 -cp src/aot/jdk/stubs -d <out> src/aot/jdk/pumpkin/library/Holders.java
 */
package pumpkin.library;

import java.util.ArrayList;
import net.minecraft.core.HolderSet;

public final class Holders {
    private Holders() {}

    /**
     * `Entity.entityTags()`: the module's set of the entity's tags.
     * shortcut: Pumpkin keeps no entity tags (no `/tag`), so the set is empty; read them from
     * the server once it keeps them.
     */
    public static java.util.Set<Object> entityTags(Object entity) {
        return new java.util.LinkedHashSet<>();
    }

    /** `Registry.registryKeySet()`: the server's keys, in its order, as the module's set. */
    public static java.util.Set<Object> keySet(net.minecraft.core.Registry<?> registry) {
        java.util.LinkedHashSet<Object> keys = new java.util.LinkedHashSet<>();
        for (Object key : registry.registryKeyList()) {
            keys.add(key);
        }
        return keys;
    }

    public static ListStream stream(HolderSet<?> set) {
        ArrayList<Object> holders = new ArrayList<>();
        int size = set.size();
        for (int i = 0; i < size; i++) {
            holders.add(set.get(i));
        }
        return ListStream.of(holders);
    }
}
