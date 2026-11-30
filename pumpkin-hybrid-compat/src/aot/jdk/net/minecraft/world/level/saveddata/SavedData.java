/*
 * Minecraft's `SavedData` for a mod's classes that extend it: the dirty flag a level's storage
 * saves by, which the server is told of. The mod's class then is the module's own. Compiled
 * into `library/`, against stubs of the server's classes, by
 *   javac --release 25 -cp src/aot/jdk/stubs -d <out> src/aot/jdk/net/minecraft/world/level/saveddata/*.java
 */
package net.minecraft.world.level.saveddata;

import net.minecraft.world.level.storage.SavedDataStorage;

public abstract class SavedData {
    private boolean dirty;

    public SavedData() {}

    public void setDirty() {
        this.setDirty(true);
    }

    public void setDirty(boolean dirty) {
        this.dirty = dirty;
        SavedDataStorage.dirty(this, dirty);
    }

    public boolean isDirty() {
        return this.dirty;
    }
}
