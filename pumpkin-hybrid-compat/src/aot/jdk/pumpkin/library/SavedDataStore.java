/*
 * `SavedDataStorage.computeIfAbsent(type)` for a mod's classes: the level's data of the type,
 * which the server keeps by the type's id once its constructor made it. A call to
 * `computeIfAbsent` becomes `SavedDataStore.computeIfAbsent`.
 * shortcut: the data is made anew each start, never read from or written to the level's
 * `data/` folder; decode and encode it with the type's codec when a mod's data must persist.
 * Compiled into `library/`, against stubs of the server's classes, by
 *   javac --release 25 -cp src/aot/jdk/stubs:<SavedData out> -d <out> src/aot/jdk/pumpkin/library/SavedDataStore.java
 */
package pumpkin.library;

import net.minecraft.world.level.saveddata.SavedData;
import net.minecraft.world.level.saveddata.SavedDataType;
import net.minecraft.world.level.storage.SavedDataStorage;

public final class SavedDataStore {
    private SavedDataStore() {}

    public static SavedData computeIfAbsent(SavedDataStorage storage, SavedDataType<?> type) {
        String key = String.valueOf(type.id());
        Object found = storage.find(key);
        if (found != null) {
            return (SavedData) found;
        }
        SavedData made = type.constructor().get();
        storage.keep(key, made);
        return made;
    }
}
