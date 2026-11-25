import java.util.SplittableRandom;
public class Mvs {
    public static void main(String[] a) {
        SplittableRandom r = new SplittableRandom(42);
        String[] names = {"sin","cos","tan","exp","log","log10","pow","cbrt","sinh","cosh","tanh","expm1","log1p","hypot","atan2"};
        int n = 2_000_000;
        for (String name : names) {
            long diff = 0;
            for (int i = 0; i < n; i++) {
                double x = switch (i % 4) { case 0 -> r.nextDouble(-10, 10); case 1 -> r.nextDouble(-1e6, 1e6); case 2 -> Double.longBitsToDouble(r.nextLong()); default -> r.nextDouble(-1, 1); };
                double y = r.nextDouble(-5, 5);
                double m, s;
                switch (name) {
                    case "sin" -> { m = Math.sin(x); s = StrictMath.sin(x); }
                    case "cos" -> { m = Math.cos(x); s = StrictMath.cos(x); }
                    case "tan" -> { m = Math.tan(x); s = StrictMath.tan(x); }
                    case "exp" -> { m = Math.exp(x); s = StrictMath.exp(x); }
                    case "log" -> { m = Math.log(x); s = StrictMath.log(x); }
                    case "log10" -> { m = Math.log10(x); s = StrictMath.log10(x); }
                    case "pow" -> { m = Math.pow(Math.abs(x) % 100, y); s = StrictMath.pow(Math.abs(x) % 100, y); }
                    case "cbrt" -> { m = Math.cbrt(x); s = StrictMath.cbrt(x); }
                    case "sinh" -> { m = Math.sinh(x); s = StrictMath.sinh(x); }
                    case "cosh" -> { m = Math.cosh(x); s = StrictMath.cosh(x); }
                    case "tanh" -> { m = Math.tanh(x); s = StrictMath.tanh(x); }
                    case "expm1" -> { m = Math.expm1(x); s = StrictMath.expm1(x); }
                    case "log1p" -> { m = Math.log1p(x); s = StrictMath.log1p(x); }
                    case "hypot" -> { m = Math.hypot(x, y); s = StrictMath.hypot(x, y); }
                    default -> { m = Math.atan2(x, y); s = StrictMath.atan2(x, y); }
                }
                if (Double.doubleToRawLongBits(m) != Double.doubleToRawLongBits(s) && !(Double.isNaN(m) && Double.isNaN(s))) diff++;
            }
            System.out.println(name + " " + diff + "/" + n);
        }
    }
}
