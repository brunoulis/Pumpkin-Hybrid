package fixture.mixin.mixins;

import fixture.mixin.Guarded;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.Constant;
import org.spongepowered.asm.mixin.injection.ModifyConstant;

@Mixin(Guarded.class)
public abstract class GuardedMixin {
    @ModifyConstant(method = "value", constant = @Constant(intValue = 0))
    private static int replaced(int zero) {
        return 1;
    }
}
