package fixture.mixin.mixins;

import fixture.mixin.Counter;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Accessor;
import org.spongepowered.asm.mixin.gen.Invoker;

@Mixin(Counter.class)
public interface CounterAccessor {
    @Accessor("count")
    int getCount();

    @Accessor("count")
    void setCount(int count);

    @Invoker("bump")
    int callBump(int by);
}
