package fixture.mixin;

/** A target whose mixin uses what the weaver does not support yet. */
public class Guarded {
    public static int value(int n) {
        return Math.abs(n);
    }
}
