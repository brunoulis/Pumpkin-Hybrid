package fixture.mixin;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import net.fabricmc.api.ModInitializer;

/**
 * The reference with real Mixin: in a Fabric server, runs the cases of the native harness for
 * `Entry` (`-Dmixinref.manifest`, `-Dmixinref.cases`) and writes `-Dmixinref.out` in the
 * oracle's format. Only `int` and `long` parameters and results, as `Entry` has.
 */
public final class Reference implements ModInitializer {
    @Override
    public void onInitialize() {
        String manifest = System.getProperty("mixinref.manifest");
        if (manifest == null) {
            return;
        }
        try {
            java.util.Map<String, String[]> methods = new java.util.HashMap<>();
            for (String line : Files.readAllLines(Path.of(manifest))) {
                String[] f = line.split("\t");
                if (f[1].equals("fixture/mixin/Entry") && !f[2].equals("guarded")) {
                    methods.put(f[0], f);
                }
            }
            List<String> out = new ArrayList<>();
            for (String line : Files.readAllLines(Path.of(System.getProperty("mixinref.cases")))) {
                String[] f = line.split("\t", -1);
                String[] m = methods.get(f[0]);
                if (m == null) {
                    continue;
                }
                MethodType type = MethodType.fromMethodDescriptorString(m[3], Reference.class.getClassLoader());
                MethodHandle handle = MethodHandles.lookup().findStatic(Entry.class, m[2], type);
                String[] raw = f[1].isEmpty() ? new String[0] : f[1].split(",");
                Object[] args = new Object[raw.length];
                for (int i = 0; i < raw.length; i++) {
                    long bits = Long.parseUnsignedLong(raw[i], 16);
                    args[i] = type.parameterType(i) == long.class ? (Object) bits : (Object) (int) bits;
                }
                String outcome;
                try {
                    Object value = handle.invokeWithArguments(args);
                    long bits = value instanceof Long l ? l : (long) (Integer) value;
                    outcome = String.format("ok:%016x", bits);
                } catch (Throwable e) {
                    outcome = "exc:" + e.getClass().getSimpleName();
                }
                out.add(f[0] + "\t" + f[1] + "\t" + outcome);
            }
            Files.write(Path.of(System.getProperty("mixinref.out")), out);
        } catch (Throwable e) {
            throw new RuntimeException(e);
        }
        System.out.println("MIXIN-REF-DONE");
    }
}
