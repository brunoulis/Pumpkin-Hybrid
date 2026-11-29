/*
 * `HolderSet.stream()` for a mod's classes: the server's holder set, read through its `size`
 * and `get`, as the module's stream. A call to `stream()` on a holder set becomes `stream`.
 * Compiled into `library/`, against a stub of Minecraft's `HolderSet`, by
 *   javac --release 25 -cp src/aot/jdk/stubs -d <out> src/aot/jdk/pumpkin/library/Holders.java
 */
package pumpkin.library;

import java.util.ArrayList;
import net.minecraft.core.HolderSet;

public final class Holders {
    private Holders() {}

    public static ListStream stream(HolderSet<?> set) {
        ArrayList<Object> holders = new ArrayList<>();
        int size = set.size();
        for (int i = 0; i < size; i++) {
            holders.add(set.get(i));
        }
        return ListStream.of(holders);
    }
}
