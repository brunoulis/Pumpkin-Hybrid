package net.minecraft.world.level.storage;
public class SavedDataStorage {
    public native Object find(String key);
    public native void keep(String key, Object data);
}
