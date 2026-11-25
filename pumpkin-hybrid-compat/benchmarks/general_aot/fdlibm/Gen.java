import java.util.*;
import java.util.function.*;
public class Gen {
    public static void main(String[] a) {
        Random r = new Random(2611);
        List<Double> xs = new ArrayList<>();
        for (int i = 0; i < 12000; i++) xs.add(r.nextGaussian() * Math.pow(10, r.nextInt(12) - 6));
        for (int i = 0; i < 6000; i++) xs.add(Double.longBitsToDouble(r.nextLong()));
        for (int i = 0; i < 6000; i++) xs.add((r.nextDouble() * 2 - 1) * 1e6);
        for (int k = -2000; k <= 2000; k++) xs.add(k * Math.PI / 4);
        for (int i = 0; i < 2000; i++) xs.add(r.nextDouble() * 2 - 1);
        double[] sp = {0.0, -0.0, 1.0, -1.0, 0.5, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, Double.MIN_VALUE, Double.MAX_VALUE, 1e-300, 710, -745, 1e22, Math.PI, Math.E};
        for (double d : sp) xs.add(d);
        String[] one = {"sin","cos","tan","asin","acos","atan","exp","log","log10","cbrt","sinh","cosh","tanh","expm1","log1p"};
        Map<String, DoubleUnaryOperator> math = Map.ofEntries(Map.entry("sin", Math::sin), Map.entry("cos", Math::cos), Map.entry("tan", Math::tan), Map.entry("asin", Math::asin), Map.entry("acos", Math::acos), Map.entry("atan", Math::atan), Map.entry("exp", Math::exp), Map.entry("log", Math::log), Map.entry("log10", Math::log10), Map.entry("cbrt", Math::cbrt), Map.entry("sinh", Math::sinh), Map.entry("cosh", Math::cosh), Map.entry("tanh", Math::tanh), Map.entry("expm1", Math::expm1), Map.entry("log1p", Math::log1p));
        Map<String, DoubleUnaryOperator> strict = Map.ofEntries(Map.entry("sin", StrictMath::sin), Map.entry("cos", StrictMath::cos), Map.entry("tan", StrictMath::tan), Map.entry("asin", StrictMath::asin), Map.entry("acos", StrictMath::acos), Map.entry("atan", StrictMath::atan), Map.entry("exp", StrictMath::exp), Map.entry("log", StrictMath::log), Map.entry("log10", StrictMath::log10), Map.entry("cbrt", StrictMath::cbrt), Map.entry("sinh", StrictMath::sinh), Map.entry("cosh", StrictMath::cosh), Map.entry("tanh", StrictMath::tanh), Map.entry("expm1", StrictMath::expm1), Map.entry("log1p", StrictMath::log1p));
        StringBuilder out = new StringBuilder();
        // Warm up so compiled code (and its intrinsics) is what answers.
        for (int w = 0; w < 3; w++) for (String f : one) for (double x : xs) { math.get(f).applyAsDouble(x); }
        for (String f : one) for (double x : xs) {
            out.append(f).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(x))).append("\t0\t")
               .append(Long.toHexString(Double.doubleToRawLongBits(math.get(f).applyAsDouble(x)))).append('\t')
               .append(Long.toHexString(Double.doubleToRawLongBits(strict.get(f).applyAsDouble(x)))).append('\n');
        }
        for (int i = 0; i < 12000; i++) {
            double x = xs.get(r.nextInt(xs.size())), y = xs.get(r.nextInt(xs.size()));
            if (i % 3 == 0) { x = r.nextDouble() * 4; y = r.nextGaussian() * 8; }
            out.append("pow\t").append(Long.toHexString(Double.doubleToRawLongBits(x))).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(y))).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(Math.pow(x, y)))).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(StrictMath.pow(x, y)))).append('\n');
            out.append("atan2\t").append(Long.toHexString(Double.doubleToRawLongBits(x))).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(y))).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(Math.atan2(x, y)))).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(StrictMath.atan2(x, y)))).append('\n');
            out.append("hypot\t").append(Long.toHexString(Double.doubleToRawLongBits(x))).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(y))).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(Math.hypot(x, y)))).append('\t').append(Long.toHexString(Double.doubleToRawLongBits(StrictMath.hypot(x, y)))).append('\n');
        }
        System.out.print(out);
    }
}
