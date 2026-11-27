package probe.fcap;

import fuzs.forgeconfigapiport.fabric.api.v5.ConfigRegistry;
import net.fabricmc.api.ModInitializer;
import net.neoforged.fml.config.ModConfig;

/** Registers the startup config as XP Tome does and prints what it read. */
public class ProbeEntrypoint implements ModInitializer {
    public void onInitialize() {
        ConfigRegistry.INSTANCE.register("fcapprobe", ModConfig.Type.STARTUP, ProbeConfig.CONFIG_SPEC, "xptome.toml");
        ProbeConfig.CONFIG.print();
    }
}
