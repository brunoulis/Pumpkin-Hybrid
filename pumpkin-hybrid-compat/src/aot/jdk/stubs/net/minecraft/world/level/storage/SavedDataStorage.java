package net.minecraft.world.level.storage;
public class SavedDataStorage {
    public native Object find(String key);
    public native Object make(String key, Object codec, Object constructor);
    public static native void dirty(Object data, boolean dirty);
}
