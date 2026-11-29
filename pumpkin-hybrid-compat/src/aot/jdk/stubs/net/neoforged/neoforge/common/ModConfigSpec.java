package net.neoforged.neoforge.common;
public class ModConfigSpec {
    public static class EnumValue<T> {}
    public static class Builder {
        public native EnumValue<?> defineEnum(String path, Enum<?> value, Object[] constants, String[] names);
    }
}
