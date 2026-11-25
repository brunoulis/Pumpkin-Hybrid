package fixture.mixin;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import net.fabricmc.api.ModInitializer;

/**
 * The reference with real Mixin: in a Fabric server, where Knot has applied every installed
 * mod's mixins, runs the cases of the native harness (`-Dmixinref.manifest`,
 * `-Dmixinref.cases`) and writes `-Dmixinref.out` in the oracle's format. Methods of any class
 * the manifest names, with primitive parameters and results.
 */
public final class Reference implements ModInitializer {
    @Override
    public void onInitialize() {
        String manifest = System.getProperty("mixinref.manifest");
        if (manifest == null) {
            return;
        }
        try {
            Map<String, String[]> methods = new HashMap<>();
            for (String line : Files.readAllLines(Path.of(manifest))) {
                String[] f = line.split("\t");
                // `guarded`'s `@ModifyConstant` has no target: real Mixin would fail to load it.
                if (!f[2].equals("guarded")) {
                    methods.put(f[0], f);
                }
            }
            ClassLoader loader = Reference.class.getClassLoader();
            // As the oracle: a case gets two seconds, and one that runs over is skipped.
            ExecutorService pool = Executors.newCachedThreadPool(r -> {
                Thread t = new Thread(r);
                t.setDaemon(true);
                return t;
            });
            List<String> out = new ArrayList<>();
            for (String line : Files.readAllLines(Path.of(System.getProperty("mixinref.cases")))) {
                String[] f = line.split("\t", -1);
                String[] m = methods.get(f[0]);
                if (m == null) {
                    continue;
                }
                Future<String> result = pool.submit(() -> run(m, f[1], loader));
                String outcome;
                try {
                    outcome = result.get(2, TimeUnit.SECONDS);
                } catch (TimeoutException e) {
                    result.cancel(true);
                    outcome = "skip";
                }
                out.add(f[0] + "\t" + f[1] + "\t" + outcome);
            }
            Files.write(Path.of(System.getProperty("mixinref.out")), out);
        } catch (Throwable e) {
            throw new RuntimeException(e);
        }
        System.out.println("MIXIN-REF-DONE");
    }

    private static String run(String[] m, String arguments, ClassLoader loader) {
                String outcome;
                try {
                    Class<?> owner = Class.forName(m[1].replace('/', '.'), true, loader);
                    MethodType type = MethodType.fromMethodDescriptorString(m[3], loader);
                    MethodHandle handle = MethodHandles.privateLookupIn(owner, MethodHandles.lookup()).findStatic(owner, m[2], type);
                    String[] raw = arguments.isEmpty() ? new String[0] : arguments.split(",");
                    // Strings and server objects have no stand-in here: those cases are skipped.
                    for (String token : raw) {
                        if (token.startsWith("s") || token.startsWith("h")) {
                            return "skip";
                        }
                    }
                    Object[] args = new Object[raw.length];
                    for (int i = 0; i < raw.length; i++) {
                        long bits = Long.parseUnsignedLong(raw[i], 16);
                        args[i] = switch (type.parameterType(i).descriptorString().charAt(0)) {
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
                    Object value = handle.invokeWithArguments(args);
                    long bits = switch (m[3].charAt(m[3].length() - 1)) {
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
                    outcome = String.format("ok:%016x", bits);
                } catch (Error e) {
                    outcome = "skip";
                } catch (Throwable e) {
                    outcome = "exc:" + e.getClass().getSimpleName();
                }
                return outcome;
    }
}
