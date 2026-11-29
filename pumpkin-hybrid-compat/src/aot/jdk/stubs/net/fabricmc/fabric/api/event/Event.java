package net.fabricmc.fabric.api.event;
public abstract class Event<T> {
    public abstract T invoker();
    public abstract void register(T listener);
}
