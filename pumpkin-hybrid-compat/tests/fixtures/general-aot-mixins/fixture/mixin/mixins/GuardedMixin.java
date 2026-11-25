package fixture.mixin.mixins;

import fixture.mixin.Guarded;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyVariable;

@Mixin(Guarded.class)
public abstract class GuardedMixin {
    @ModifyVariable(method = "value", at = @At("HEAD"), argsOnly = true)
    private static int negate(int n) {
        return -n;
    }
}
