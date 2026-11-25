package fixture;

/** `Math`'s functions HotSpot computes with its own stubs, which `general_libm.S` translates. */
public final class Transcendental {
    private static double sample(long n) {
        return switch ((int) (n & 7)) {
            case 0 -> n * 0.37;
            case 1 -> Double.longBitsToDouble(n * 0x9E3779B97F4A7C15L);
            case 2 -> n * 1.0e-9;
            case 3 -> n * 1.0e5;
            case 4 -> -n * 0.013;
            case 5 -> Double.NaN;
            case 6 -> n < 0 ? Double.NEGATIVE_INFINITY : 0.0;
            default -> n * 123.456;
        };
    }

    public static long trig(long n) {
        double x = sample(n);
        return Double.doubleToRawLongBits(Math.sin(x)) ^ Double.doubleToRawLongBits(Math.cos(x)) * 31
            ^ Double.doubleToRawLongBits(Math.tan(x)) * 961;
    }

    public static long exponential(long n) {
        double x = sample(n);
        return Double.doubleToRawLongBits(Math.exp(x)) ^ Double.doubleToRawLongBits(Math.log(x)) * 31
            ^ Double.doubleToRawLongBits(Math.log10(x)) * 961;
    }

    public static long powers(long n, long m) {
        double x = sample(n), y = sample(m) * 1.0e-3;
        return Double.doubleToRawLongBits(Math.pow(x, y)) ^ Double.doubleToRawLongBits(Math.pow(x, (double) (m % 9)))
            ^ Double.doubleToRawLongBits(Math.cbrt(x)) * 31 ^ Double.doubleToRawLongBits(Math.tanh(x)) * 961;
    }
}
