/*
 * MixinExtras' `Operation`, as the general frontend models it: the original operation a
 * `@WrapOperation` handler may call. Compiled into `src/aot/jdk/mixin/Operation.class`.
 */
package com.llamalad7.mixinextras.injector.wrapoperation;

public interface Operation<R> {
    R call(Object... args);
}
