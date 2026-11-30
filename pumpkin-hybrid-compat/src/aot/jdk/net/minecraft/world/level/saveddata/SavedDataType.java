/*
 * Minecraft's `SavedDataType` record for a mod's saved data: its id, constructor, codec and
 * data fix type. See `SavedData`.
 */
package net.minecraft.world.level.saveddata;

import com.mojang.serialization.Codec;
import java.util.function.Supplier;
import net.minecraft.resources.Identifier;
import net.minecraft.util.datafix.DataFixTypes;

public final class SavedDataType<T extends SavedData> {
    private final Identifier id;
    private final Supplier<T> constructor;
    private final Codec<T> codec;
    private final DataFixTypes dataFixType;

    public SavedDataType(Identifier id, Supplier<T> constructor, Codec<T> codec, DataFixTypes dataFixType) {
        this.id = id;
        this.constructor = constructor;
        this.codec = codec;
        this.dataFixType = dataFixType;
    }

    public Identifier id() {
        return this.id;
    }

    public Supplier<T> constructor() {
        return this.constructor;
    }

    public Codec<T> codec() {
        return this.codec;
    }

    public DataFixTypes dataFixType() {
        return this.dataFixType;
    }
}
