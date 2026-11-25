package fixture.mixin.mixins;

import fixture.mixin.Guarded;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

@Mixin(Guarded.class)
public abstract class GuardedMixin {
    @Redirect(method = "value", at = @At(value = "INVOKE", target = "Ljava/lang/Math;abs(I)I"))
    private static int negate(int n) {
        return -n;
    }
}
