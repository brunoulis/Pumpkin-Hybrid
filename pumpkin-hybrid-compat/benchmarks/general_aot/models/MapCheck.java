// The fastutil map model against java.util.HashMap, 600 000 random operations:
//   javac --release 25 -d <out> src/aot/jdk/it/unimi/dsi/fastutil/{longs,objects}/*.java
//   javac --release 25 -cp <out> -d <out> benchmarks/general_aot/models/MapCheck.java
//   java -cp <out> MapCheck
import it.unimi.dsi.fastutil.longs.*;
import java.util.*;

public class MapCheck {
    public static void main(String[] args) {
        Random random = new Random(7);
        for (int round = 0; round < 200; round++) {
            Long2ObjectOpenHashMap<Integer> map = new Long2ObjectOpenHashMap<>();
            HashMap<Long, Integer> reference = new HashMap<>();
            for (int step = 0; step < 3000; step++) {
                long k = ((long) random.nextInt(40) << 38) | random.nextInt(8) | ((long) random.nextInt(40) << 12);
                int op = random.nextInt(5);
                Integer v = random.nextInt(1000);
                Object a, b;
                if (op == 0) { a = map.put(k, v); b = reference.put(k, v); }
                else if (op == 1) { a = map.remove(k); b = reference.remove(k); }
                else if (op == 2) { a = map.get(k); b = reference.get(k); }
                else if (op == 3) {
                    a = map.compute(k, (key, old) -> old == null ? v : (old % 3 == 0 ? null : old + 1));
                    b = reference.compute(k, (key, old) -> old == null ? v : (old % 3 == 0 ? null : old + 1));
                } else { if (random.nextInt(50) == 0) { map.clear(); reference.clear(); } a = map.size(); b = reference.size(); }
                if (!Objects.equals(a, b) || map.size() != reference.size()) throw new AssertionError(round + "/" + step + " op " + op + ": " + a + " != " + b);
            }
            int seen = 0;
            for (var it = Long2ObjectMaps.fastIterator(map); it.hasNext(); seen++) {
                var e = it.next();
                if (!Objects.equals(reference.get(e.getLongKey()), e.getValue())) throw new AssertionError("entry");
            }
            if (seen != reference.size()) throw new AssertionError("count");
        }
        System.out.println("ok");
    }
}
