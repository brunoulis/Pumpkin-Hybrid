package org.spongepowered.asm.mixin.injection.callback;

public class CallbackInfo implements Cancellable {
    private final String name;
    private final boolean cancellable;
    private boolean cancelled;

    public CallbackInfo(String name, boolean cancellable) {
        this.name = name;
        this.cancellable = cancellable;
    }

    public String getId() { return name; }

    public final boolean isCancellable() { return cancellable; }

    public final boolean isCancelled() { return cancelled; }

    public void cancel() throws CancellationException {
        if (!cancellable) {
            throw new CancellationException("The call " + name + " is not cancellable.");
        }
        cancelled = true;
    }
}
