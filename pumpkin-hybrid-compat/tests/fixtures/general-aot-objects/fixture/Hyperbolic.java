package fixture;

public final class Hyperbolic {
    /** `sinh`, `cosh`, `expm1` and `log1p`, which HotSpot computes as fdlibm. */
    public static long hyperbolic(double x) {
        double total = Math.sinh(x) + 3 * Math.cosh(x / 7) + Math.expm1(x / 3) + Math.log1p(Math.abs(x));
        return Double.doubleToRawLongBits(total) ^ Double.doubleToRawLongBits(StrictMath.sinh(x * 0.1));
    }

    /** `atan2` in every quadrant and at the axes. */
    public static long angle(double y, double x) {
        return Double.doubleToRawLongBits(Math.atan2(y, x)) * 31 + Double.doubleToRawLongBits(StrictMath.atan2(x, -y));
    }

    public static double distance(double x, double y) {
        return Math.hypot(x, y) + StrictMath.hypot(x * 1e300, y);
    }

    public static double strictExp(double x) {
        return StrictMath.exp(x);
    }
}
