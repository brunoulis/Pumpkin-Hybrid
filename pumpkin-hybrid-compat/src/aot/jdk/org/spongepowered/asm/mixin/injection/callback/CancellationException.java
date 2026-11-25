package org.spongepowered.asm.mixin.injection.callback;

/** Thrown when a callback that is not cancellable is cancelled, as Mixin does. */
public class CancellationException extends RuntimeException {
    public CancellationException() {}
    public CancellationException(String message) { super(message); }
}
