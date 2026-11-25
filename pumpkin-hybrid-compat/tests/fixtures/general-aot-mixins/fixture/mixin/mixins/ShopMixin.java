package fixture.mixin.mixins;

import com.llamalad7.mixinextras.injector.ModifyExpressionValue;
import com.llamalad7.mixinextras.injector.ModifyReturnValue;
import fixture.mixin.Shop;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.ModifyArg;
import org.spongepowered.asm.mixin.injection.Redirect;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

@Mixin(Shop.class)
public abstract class ShopMixin {
    @Redirect(method = "price", at = @At(value = "INVOKE", target = "Lfixture/mixin/Shop;base(I)I"))
    private static int hundred(int n) {
        return n * 100;
    }

    @ModifyArg(method = "total", at = @At(value = "INVOKE", target = "Ljava/lang/Math;max(II)I"), index = 1)
    private static int raise(int b) {
        return b + 1000;
    }

    @ModifyReturnValue(method = "tax", at = @At("RETURN"))
    private static int twice(int original) {
        return original * 2;
    }

    @ModifyExpressionValue(method = "discounted", at = @At(value = "INVOKE", target = "Lfixture/mixin/Shop;base(I)I"))
    private static int lower(int value) {
        return value - 1;
    }

    @Inject(method = "audited", at = @At(value = "INVOKE", target = "Lfixture/mixin/Shop;record(I)V"), cancellable = true)
    private static void refuseLarge(int n, CallbackInfoReturnable<Integer> cir) {
        if (n > 5) {
            cir.setReturnValue(-5);
        }
    }
}
