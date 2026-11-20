package proof;

import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.network.protocol.game.ClientboundSetSubtitleTextPacket;
import net.minecraft.network.protocol.game.ClientboundSetTitleTextPacket;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(ClientPacketListener.class)
final class TitleProbe {
    @Inject(method = "setTitleText", at = @At("TAIL"))
    private void logTitle(ClientboundSetTitleTextPacket packet, CallbackInfo callback) {
        System.out.println("HYBRID_TITLE: " + packet.text().getString());
    }

    @Inject(method = "setSubtitleText", at = @At("TAIL"))
    private void logSubtitle(ClientboundSetSubtitleTextPacket packet, CallbackInfo callback) {
        System.out.println("HYBRID_SUBTITLE: " + packet.text().getString());
    }
}
