package fixture.mixin.mixins;

import fixture.mixin.Counter;
import com.llamalad7.mixinextras.injector.wrapoperation.Operation;
import com.llamalad7.mixinextras.injector.wrapoperation.WrapOperation;
import com.llamalad7.mixinextras.injector.wrapmethod.WrapMethod;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

@Mixin(Counter.class)
public abstract class CounterMixin {
    @Shadow private int count;

    @Unique private int resets;

    /** A negative step is refused: the call returns -1 without running. */
    @Inject(method = "bump", at = @At("HEAD"), cancellable = true)
    private void refuseNegative(int by, CallbackInfoReturnable<Integer> cir) {
        if (by < 0) {
            cir.setReturnValue(-1);
        }
    }

    /** Every result of `doubled` gains one. */
    @Inject(method = "doubled", at = @At("RETURN"), cancellable = true)
    private void plusOne(CallbackInfoReturnable<Integer> cir) {
        cir.setReturnValue(cir.getReturnValue() + 1);
    }

    /** After a reset, the count is the number of resets so far. */
    @Inject(method = "reset", at = @At("TAIL"))
    private void countResets(CallbackInfo ci) {
        resets = bumpResets();
        count = resets;
    }

    /** An instance method wrapped whole: the operation keeps the receiver. */
    @WrapMethod(method = "scaled")
    private int wrapScaled(int by, Operation<Integer> original) {
        return original.call(by + 1) + 1;
    }

    /** The receiver of a wrapped instance call comes first. */
    @WrapOperation(method = "triple", at = @At(value = "INVOKE", target = "Lfixture/mixin/Counter;count()I"))
    private int tenfold(Counter self, Operation<Integer> original) {
        return original.call(self) * 10;
    }

    @Unique
    private int bumpResets() {
        return resets + 1;
    }
}
