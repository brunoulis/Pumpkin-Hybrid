import java.io.*;
import java.lang.invoke.*;
import java.net.*;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;

/** Runs the general AOT cases on the JVM: same input and output format as `aot-general-run`. */
public class Oracle {
    public static void main(String[] a) throws Exception {
        List<URL> urls = new ArrayList<>();
        for (String entry : a[2].split(":")) urls.add(Path.of(entry).toUri().toURL());
        ClassLoader loader = new URLClassLoader(urls.toArray(new URL[0]), ClassLoader.getPlatformClassLoader());
        Map<String, String[]> manifest = new HashMap<>();
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            String[] f = line.split("\t");
            manifest.put(f[0], f);
        }
        Map<String, MethodHandle> handles = new HashMap<>();
        Set<String> broken = new HashSet<>();
        ExecutorService pool = Executors.newCachedThreadPool(r -> { Thread t = new Thread(r); t.setDaemon(true); return t; });
        PrintStream out = new PrintStream(new FileOutputStream(FileDescriptor.out), false);
        for (String line : Files.readAllLines(Path.of(a[1]))) {
            String[] f = line.split("\t", -1);
            String symbol = f[0];
            if (broken.contains(symbol)) { out.println(symbol + "\t" + f[1] + "\tskip"); continue; }
            String[] m = manifest.get(symbol);
            String descriptor = m[3];
            Future<String> result = pool.submit(() -> {
                MethodHandle h = handles.get(symbol);
                if (h == null) {
                    Class<?> owner = Class.forName(m[1].replace('/', '.'), true, loader);
                    MethodType type = MethodType.fromMethodDescriptorString(descriptor, loader);
                    h = MethodHandles.privateLookupIn(owner, MethodHandles.lookup()).findStatic(owner, m[2], type);
                    handles.put(symbol, h);
                }
                String params = descriptor.substring(1, descriptor.indexOf(')'));
                String[] raw = f[1].isEmpty() ? new String[0] : f[1].split(",");
                Object[] args = new Object[params.length()];
                for (int i = 0; i < args.length; i++) {
                    long bits = Long.parseUnsignedLong(raw[i], 16);
                    args[i] = switch (params.charAt(i)) {
                        case 'Z' -> bits != 0;
                        case 'B' -> (byte) bits;
                        case 'C' -> (char) bits;
                        case 'S' -> (short) bits;
                        case 'I' -> (int) bits;
                        case 'J' -> bits;
                        case 'F' -> Float.intBitsToFloat((int) bits);
                        case 'D' -> Double.longBitsToDouble(bits);
                        default -> throw new IllegalStateException();
                    };
                }
                Object value;
                try {
                    value = h.invokeWithArguments(args);
                } catch (ArithmeticException e) {
                    return "exc:ArithmeticException";
                } catch (NullPointerException e) {
                    return "exc:NullPointerException";
                } catch (NegativeArraySizeException e) {
                    return "exc:NegativeArraySizeException";
                } catch (ArrayIndexOutOfBoundsException e) {
                    return "exc:ArrayIndexOutOfBoundsException";
                } catch (ClassCastException e) {
                    return "exc:ClassCastException";
                } catch (StringIndexOutOfBoundsException e) {
                    return "exc:StringIndexOutOfBoundsException";
                } catch (IllegalArgumentException e) {
                    return "exc:IllegalArgumentException";
                } catch (Exception e) {
                    // Exceptions of the JAR too; errors such as ExceptionInInitializerError skip.
                    return "exc:" + e.getClass().getSimpleName();
                } catch (Throwable e) {
                    throw new RuntimeException(e);
                }
                long bits = switch (descriptor.charAt(descriptor.length() - 1)) {
                    case 'Z' -> ((Boolean) value) ? 1 : 0;
                    case 'B' -> (Byte) value;
                    case 'C' -> (Character) value;
                    case 'S' -> (Short) value;
                    case 'I' -> (Integer) value;
                    case 'J' -> (Long) value;
                    case 'F' -> Float.floatToRawIntBits((Float) value) & 0xffffffffL;
                    case 'D' -> Double.doubleToRawLongBits((Double) value);
                    default -> throw new IllegalStateException();
                };
                return String.format("ok:%016x", bits);
            });
            String outcome;
            try {
                outcome = result.get(2, TimeUnit.SECONDS);
            } catch (TimeoutException e) {
                broken.add(symbol); outcome = "skip";
            } catch (ExecutionException e) {
                broken.add(symbol); outcome = "skip";
            }
            out.println(symbol + "\t" + f[1] + "\t" + outcome);
        }
        out.flush();
        System.exit(0);
    }
}
