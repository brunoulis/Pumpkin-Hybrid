/*
 * The template of each wrapped operation: the weaver renames a copy per call site and
 * replaces `call` with the original call, unboxing the arguments and boxing the result.
 */
package pumpkin.mixin;

import com.llamalad7.mixinextras.injector.wrapoperation.Operation;

public final class OperationTemplate implements Operation<Object> {
    public Object call(Object... args) {
        return null;
    }
}
