import java.util.*;
public class Gen {
    public static void main(String[] a) {
        Random r = new Random(2611);
        List<Long> bits = new ArrayList<>();
        for (int i = 0; i < 120000; i++) bits.add(r.nextLong());
        for (int e = -1074; e <= 1023; e++) { double p = Math.scalb(1.0, e); bits.add(Double.doubleToRawLongBits(p)); bits.add(Double.doubleToRawLongBits(Math.nextUp(p))); bits.add(Double.doubleToRawLongBits(Math.nextDown(p))); }
        double[] edge = {0.0, -0.0, 1.0, 0.1, 0.001, 0.0009999999999999998, 1e7, 9999999.999999998, 1e-3, 1e21, 1e22, 1e23, 2e23, 4.9e-324, Double.MAX_VALUE, Double.MIN_NORMAL, 100.0, 123456.789, 1.0E-5, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, 0.3, 2.0/3, 1e-300};
        for (double d : edge) bits.add(Double.doubleToRawLongBits(d));
        for (int i = 0; i < 70000; i++) bits.add((long) r.nextInt() << 32 | 0x1L << 63 >>> 1);
        StringBuilder out = new StringBuilder();
        for (long b : bits) {
            double d = Double.longBitsToDouble(b);
            float f = (float) d;
            out.append(Long.toHexString(b)).append('\t').append(Double.toString(d)).append('\t').append(Float.toString(f)).append('\n');
        }
        System.out.print(out);
    }
}
