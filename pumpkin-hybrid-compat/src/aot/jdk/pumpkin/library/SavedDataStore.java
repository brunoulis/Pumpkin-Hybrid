/*
 * `SavedDataStorage.computeIfAbsent(type)` for a mod's classes: the level's data of the type,
 * which the server keeps by the type's id: read from the level's `data/` folder with the type's
 * codec, else made by its constructor, in the module's permanent arena as the level keeps it
 * (also when a chunk hook asks first). The server writes it back with the codec as it stops.
 * A call to `computeIfAbsent` becomes `SavedDataStore.computeIfAbsent`.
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
        return (SavedData) storage.make(key, type.codec(), type.constructor());
    }
}
