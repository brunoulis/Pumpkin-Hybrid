/*
 * NeoForge's `ModConfigSpec.Builder.defineEnum(path, default)` for the server's config builder:
 * calls to it in a mod's classes are rewritten to `define`, which hands the server the enum's
 * constants and their names, as the server cannot read the mod's enums. Its `EnumValue.get`
 * then answers one of these constants.
 * Compiled into `library/`, against a stub of NeoForge's `ModConfigSpec`, by
 *   javac --release 25 -cp src/aot/jdk/stubs -d <out> src/aot/jdk/pumpkin/library/ConfigEnums.java
 */
package pumpkin.library;

import net.neoforged.neoforge.common.ModConfigSpec;

public final class ConfigEnums {
    private ConfigEnums() {}

    public static ModConfigSpec.EnumValue<?> define(
            ModConfigSpec.Builder builder, String path, Enum<?> value) {
        Object[] constants = value.getDeclaringClass().getEnumConstants();
        String[] names = new String[constants.length];
        for (int i = 0; i < constants.length; i++) {
            names[i] = ((Enum<?>) constants[i]).name();
        }
        return builder.defineEnum(path, value, constants, names);
    }
}
