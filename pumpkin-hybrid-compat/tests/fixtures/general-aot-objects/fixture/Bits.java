package fixture;

/** `Integer.highestOneBit` on any int, the sign bit and zero included. */
public final class Bits {
    private Bits() {}

    public static int highest(int value) {
        return Integer.highestOneBit(value);
    }
}
