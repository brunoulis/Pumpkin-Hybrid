package probe.components;

import com.mojang.serialization.Codec;
import com.mojang.serialization.DataResult;
import net.fabricmc.api.ModInitializer;
import net.minecraft.core.Registry;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.resources.Identifier;
import net.minecraft.util.ExtraCodecs;
import net.minecraft.util.Unit;

/** XP Tome's six component types, defined as it defines them, without its items. */
public class ComponentProbe implements ModInitializer {
    public void onInitialize() {
        register("stored_xp", DataComponentType.<Integer>builder().persistent(ExtraCodecs.NON_NEGATIVE_INT).networkSynchronized(ByteBufCodecs.VAR_INT).cacheEncoding().build());
        register("max_xp", DataComponentType.<Integer>builder().persistent(ExtraCodecs.POSITIVE_INT).networkSynchronized(ByteBufCodecs.VAR_INT).cacheEncoding().build());
        register("retrieval_percentage", DataComponentType.<Double>builder().persistent(Codec.DOUBLE.validate(ComponentProbe::validate)).networkSynchronized(ByteBufCodecs.DOUBLE).cacheEncoding().build());
        register("retrieve_xp_orbs", DataComponentType.<Unit>builder().persistent(Unit.CODEC).networkSynchronized(StreamCodec.unit(Unit.INSTANCE)).cacheEncoding().build());
        register("retrieve_until_next_level", DataComponentType.<Unit>builder().persistent(Unit.CODEC).networkSynchronized(StreamCodec.unit(Unit.INSTANCE)).cacheEncoding().build());
        register("store_until_previous_level", DataComponentType.<Unit>builder().persistent(Unit.CODEC).networkSynchronized(StreamCodec.unit(Unit.INSTANCE)).cacheEncoding().build());
    }

    private static void register(String path, DataComponentType<?> type) {
        Registry.register(BuiltInRegistries.DATA_COMPONENT_TYPE, Identifier.fromNamespaceAndPath("xpbook", path), type);
    }

    private static DataResult<Double> validate(double value) {
        return value >= 0.0 && value <= 1.0 ? DataResult.success(value) : DataResult.error(() -> "Value must be within range [0.0;1.0]: " + value);
    }
}
