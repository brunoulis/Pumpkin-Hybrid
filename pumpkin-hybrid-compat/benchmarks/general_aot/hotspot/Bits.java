import java.nio.file.*;
import java.util.*;

/** Prints the bits of each Math function on the inputs of inputs.txt (hex x, hex y per line). */
public final class Bits {
    public static void main(String[] args) throws Exception {
        StringBuilder out = new StringBuilder();
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            String[] p = line.split(" ");
            double x = Double.longBitsToDouble(Long.parseUnsignedLong(p[0], 16));
            double y = Double.longBitsToDouble(Long.parseUnsignedLong(p[1], 16));
            double[] r = { Math.sin(x), Math.cos(x), Math.tan(x), Math.exp(x), Math.log(x),
                Math.log10(x), Math.pow(x, y), Math.cbrt(x), Math.tanh(x) };
            for (double v : r) out.append(Long.toHexString(Double.doubleToRawLongBits(v))).append(' ');
            out.append('\n');
        }
        System.out.print(out);
    }
}
