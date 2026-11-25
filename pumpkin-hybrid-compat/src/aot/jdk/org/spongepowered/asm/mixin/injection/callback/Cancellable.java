/*
 * The general frontend's Mixin callback types: the public API that injected code calls, with
 * Mixin's behaviour, compiled into `src/aot/jdk/mixin/*.class` with
 *   javac --release 25 -d <out> src/aot/jdk/org/spongepowered/asm/mixin/injection/callback/*.java
 */
package org.spongepowered.asm.mixin.injection.callback;

public interface Cancellable {
    boolean isCancellable();
    boolean isCancelled();
    void cancel() throws CancellationException;
}
