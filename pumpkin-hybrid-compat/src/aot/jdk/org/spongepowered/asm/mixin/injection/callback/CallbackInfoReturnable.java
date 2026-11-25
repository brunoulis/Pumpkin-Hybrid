package org.spongepowered.asm.mixin.injection.callback;

public class CallbackInfoReturnable<R> extends CallbackInfo {
    private Object returnValue;

    public CallbackInfoReturnable(String name, boolean cancellable) { super(name, cancellable); }
    public CallbackInfoReturnable(String name, boolean cancellable, R value) { super(name, cancellable); returnValue = value; }
    public CallbackInfoReturnable(String name, boolean cancellable, byte value) { super(name, cancellable); returnValue = value; }
    public CallbackInfoReturnable(String name, boolean cancellable, char value) { super(name, cancellable); returnValue = value; }
    public CallbackInfoReturnable(String name, boolean cancellable, double value) { super(name, cancellable); returnValue = value; }
    public CallbackInfoReturnable(String name, boolean cancellable, float value) { super(name, cancellable); returnValue = value; }
    public CallbackInfoReturnable(String name, boolean cancellable, int value) { super(name, cancellable); returnValue = value; }
    public CallbackInfoReturnable(String name, boolean cancellable, long value) { super(name, cancellable); returnValue = value; }
    public CallbackInfoReturnable(String name, boolean cancellable, short value) { super(name, cancellable); returnValue = value; }
    public CallbackInfoReturnable(String name, boolean cancellable, boolean value) { super(name, cancellable); returnValue = value; }

    /** Cancels the call, as Mixin's does, then keeps the value. */
    public void setReturnValue(R value) throws CancellationException {
        super.cancel();
        returnValue = value;
    }

    @SuppressWarnings("unchecked")
    public R getReturnValue() { return (R) returnValue; }

    public byte getReturnValueB() { return returnValue == null ? 0 : (Byte) returnValue; }
    public char getReturnValueC() { return returnValue == null ? 0 : (Character) returnValue; }
    public double getReturnValueD() { return returnValue == null ? 0.0 : (Double) returnValue; }
    public float getReturnValueF() { return returnValue == null ? 0.0F : (Float) returnValue; }
    public int getReturnValueI() { return returnValue == null ? 0 : (Integer) returnValue; }
    public long getReturnValueJ() { return returnValue == null ? 0L : (Long) returnValue; }
    public short getReturnValueS() { return returnValue == null ? 0 : (Short) returnValue; }
    public boolean getReturnValueZ() { return returnValue == null ? false : (Boolean) returnValue; }
}
