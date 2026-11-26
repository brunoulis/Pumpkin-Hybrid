import java.io.*;
import java.lang.reflect.*;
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
        // The server behind host interfaces: a recording proxy per handle, as the native host.
        Host host = new Host(loader);
        Set<String> broken = new HashSet<>();
        ExecutorService pool = Executors.newCachedThreadPool(r -> { Thread t = new Thread(r); t.setDaemon(true); return t; });
        PrintStream out = new PrintStream(new FileOutputStream(FileDescriptor.out), false);
        // The results and the reasons go to the process's own descriptors; what the code under
        // test prints is dropped, so it cannot mix into them.
        PrintStream reasons = new PrintStream(new FileOutputStream(FileDescriptor.err), true);
        System.setOut(new PrintStream(OutputStream.nullOutputStream()));
        System.setErr(new PrintStream(OutputStream.nullOutputStream()));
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
                Class<?>[] params = MethodType.fromMethodDescriptorString(descriptor, loader).parameterArray();
                String[] raw = f[1].isEmpty() ? new String[0] : f[1].split(",");
                Object[] args = new Object[params.length];
                host.calls.get().clear();
                for (int i = 0; i < args.length; i++) {
                    if (raw[i].startsWith("s")) {
                        args[i] = new String(HexFormat.of().parseHex(raw[i].substring(1)), java.nio.charset.StandardCharsets.UTF_8);
                        continue;
                    }
                    if (raw[i].startsWith("h")) {
                        long handle = Long.parseLong(raw[i].substring(1));
                        args[i] = handle == 0 ? null : host.object(handle, params[i]);
                        continue;
                    }
                    long bits = Long.parseUnsignedLong(raw[i], 16);
                    args[i] = switch (params[i].descriptorString().charAt(0)) {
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
                    return withCalls(host, "exc:ArithmeticException");
                } catch (NullPointerException e) {
                    return withCalls(host, "exc:NullPointerException");
                } catch (NegativeArraySizeException e) {
                    return withCalls(host, "exc:NegativeArraySizeException");
                } catch (ArrayIndexOutOfBoundsException e) {
                    return withCalls(host, "exc:ArrayIndexOutOfBoundsException");
                } catch (ClassCastException e) {
                    return withCalls(host, "exc:ClassCastException");
                } catch (StringIndexOutOfBoundsException e) {
                    return withCalls(host, "exc:StringIndexOutOfBoundsException");
                } catch (IllegalArgumentException e) {
                    // A subclass the code throws itself, such as NumberFormatException, keeps its name.
                    return withCalls(host, "exc:" + (e.getClass() == IllegalArgumentException.class
                        ? "IllegalArgumentException" : e.getClass().getSimpleName()));
                } catch (Exception e) {
                    // Exceptions of the JAR too; errors such as ExceptionInInitializerError skip.
                    return withCalls(host, "exc:" + e.getClass().getSimpleName());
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
                    case 'V' -> 0L;
                    default -> throw new IllegalStateException();
                };
                String outcome = String.format("ok:%016x", bits);
                List<String> calls = host.calls.get();
                return calls.isEmpty() ? outcome : outcome + ";" + String.join("|", calls);
            });
            String outcome;
            try {
                outcome = result.get(2, TimeUnit.SECONDS);
            } catch (TimeoutException e) {
                result.cancel(true);
                broken.add(symbol); outcome = "skip";
                reasons.println(symbol + "\ttimeout");
            } catch (ExecutionException e) {
                broken.add(symbol); outcome = "skip";
                reasons.println(symbol + "\t" + e.getCause());
                if (System.getenv("ORACLE_TRACE") != null) e.getCause().printStackTrace(reasons);
            }
            out.println(symbol + "\t" + f[1] + "\t" + outcome);
        }
        out.flush();
        System.exit(0);
    }

    /** An outcome with the server calls the case made before it, as the native host prints. */
    static String withCalls(Host host, String outcome) {
        List<String> calls = host.calls.get();
        return calls.isEmpty() ? outcome : outcome + ";" + String.join("|", calls);
    }

    /** Records each call as `name#handle(arguments)` and answers from the receiver's handle. */
    static final class Host {
        final ClassLoader loader;
        final Map<Long, Object> objects = new HashMap<>();
        final Map<Object, Long> handles = new IdentityHashMap<>();
        /** Per case thread: a case that timed out keeps running and must not touch the next one's. */
        final ThreadLocal<List<String>> calls = ThreadLocal.withInitial(ArrayList::new);

        Host(ClassLoader loader) {
            this.loader = loader;
        }

        /** The handle's object, made again for a type the earlier one does not implement. */
        Object object(long handle, Class<?> type) {
            Object known = objects.get(handle);
            if (known != null && type.isInstance(known)) return known;
            Object proxy = java.lang.reflect.Proxy.newProxyInstance(loader, new Class<?>[] {type}, (self, method, args) -> answer(handle, method, args));
            handles.put(proxy, handle);
            objects.put(handle, proxy);
            return proxy;
        }

        Object answer(long handle, Method method, Object[] args) {
            switch (method.getName()) {
                case "equals": if (method.getParameterCount() == 1) return args[0] == objects.get(handle); break;
                case "hashCode": if (method.getParameterCount() == 0) return (int) handle; break;
                case "toString": if (method.getParameterCount() == 0) return "#" + handle; break;
                default: break;
            }
            StringBuilder rendered = new StringBuilder();
            int count = args == null ? 0 : args.length;
            for (int i = 0; i < count; i++) {
                if (i > 0) rendered.append(',');
                Object arg = args[i];
                if (arg == null) rendered.append("null");
                else if (arg instanceof String text) rendered.append('"').append(text).append('"');
                else if (arg instanceof Boolean flag) rendered.append(flag ? 1 : 0);
                else if (arg instanceof Character unit) rendered.append((int) unit);
                else if (arg instanceof Number number) rendered.append(number.longValue());
                else rendered.append('#').append(handles.get(arg));
            }
            calls.get().add(method.getName() + "#" + handle + "(" + rendered + ")");
            long value = handle * 10 + count;
            Class<?> type = method.getReturnType();
            if (type == void.class) return null;
            if (type == boolean.class) return (handle & 1) == 1;
            if (type == byte.class) return (byte) value;
            if (type == short.class) return (short) value;
            if (type == char.class) return (char) value;
            if (type == int.class) return (int) value;
            if (type == long.class) return value;
            if (type == float.class) return (float) value;
            if (type == double.class) return (double) value;
            if (type == String.class) return method.getName() + "#" + handle;
            return object(handle + 100, type);
        }
    }
}
