// The collection models of src/aot/jdk against the JDK, 400 rounds of random operations:
//   sed "s/^package java.util;/package check;\nimport java.util.*;/; s/IdentityHashMap()/ModelIdentityHashMap()/;
//        s/class IdentityHashMap/class ModelIdentityHashMap/"
//     src/aot/jdk/java/util/IdentityHashMap.java > <out>/check/ModelIdentityHashMap.java
//   javac --release 25 -d <out> <out>/check/ModelIdentityHashMap.java src/aot/jdk/pumpkin/library/*.java
//   javac --release 25 -cp <out> -d <out> benchmarks/general_aot/models/CollectionsCheck.java
//   java -cp <out> CollectionsCheck
import check.ModelIdentityHashMap;
import java.util.*;
import java.util.function.*;
import pumpkin.library.*;

public class CollectionsCheck {
    record Box(int key, int tag) {}

    static void same(Object a, Object b, String what) {
        if (!Objects.equals(a, b)) throw new AssertionError(what + ": " + a + " != " + b);
    }

    public static void main(String[] args) {
        Random random = new Random(1127);
        for (int round = 0; round < 400; round++) {
            List<Object> model = new ArrayList<>(), reference = new ArrayList<>();
            Box[] pool = new Box[20];
            for (int i = 0; i < pool.length; i++) pool[i] = new Box(random.nextInt(6), i);
            Set<Object> modelSet = SetFromMap.of(new ModelIdentityHashMap<>());
            Set<Object> referenceSet = Collections.newSetFromMap(new IdentityHashMap<>());
            for (int step = 0; step < 300; step++) {
                int op = random.nextInt(9);
                Box box = pool[random.nextInt(pool.length)];
                switch (op) {
                    case 0 -> { model.add(box); reference.add(box); }
                    case 1 -> {
                        List<Object> more = new ArrayList<>();
                        for (int k = random.nextInt(4); k > 0; k--) more.add(pool[random.nextInt(pool.length)]);
                        same(Lists.addAll(model, more), reference.addAll(more), "addAll");
                        if (random.nextInt(20) == 0) same(Lists.addAll(model, model), reference.addAll(reference), "addAll self");
                    }
                    case 2 -> {
                        int k = random.nextInt(6);
                        List<Object> seenModel = new ArrayList<>(), seenReference = new ArrayList<>();
                        same(Lists.removeIf(model, e -> { seenModel.add(e); return ((Box) e).key() == k; }),
                             reference.removeIf(e -> { seenReference.add(e); return ((Box) e).key() == k; }), "removeIf");
                        same(seenModel, seenReference, "removeIf order");
                    }
                    case 3 -> {
                        Lists.sort(model, Lists.comparingDouble(e -> ((Box) e).key()));
                        reference.sort(Comparator.comparingDouble(e -> ((Box) e).key()));
                    }
                    case 4 -> {
                        if (!model.isEmpty()) {
                            int i = random.nextInt(model.size()), j = random.nextInt(model.size());
                            Lists.swap(model, i, j);
                            Collections.swap(reference, i, j);
                        }
                    }
                    case 5 -> {
                        ArrayList<Object> copy = new ArrayList<>();
                        Lists.init(copy, model);
                        same(copy, new ArrayList<>(reference), "copy");
                    }
                    case 6 -> same(modelSet.add(box), referenceSet.add(box), "set add");
                    case 7 -> same(modelSet.contains(box), referenceSet.contains(box), "set contains");
                    default -> {
                        same(modelSet.remove(box), referenceSet.remove(box), "set remove");
                        if (random.nextInt(30) == 0) { modelSet.clear(); referenceSet.clear(); }
                    }
                }
                same(model, reference, "list after op " + op);
                same(modelSet.size(), referenceSet.size(), "set size");
                same(modelSet.isEmpty(), referenceSet.isEmpty(), "set empty");
            }
            List<Object> both = new ArrayList<>(reference);
            same(Lists.addAll(modelSet, both), referenceSet.addAll(both), "set addAll");
            same(modelSet.size(), referenceSet.size(), "set size after addAll");
            List<Integer> numbers = new ArrayList<>();
            for (int k = random.nextInt(50); k > 0; k--) numbers.add(random.nextInt());
            same(ListStream.of(numbers).mapToInt(e -> ((Integer) e).intValue()).sum(),
                 numbers.stream().mapToInt(Integer::intValue).sum(), "sum");
        }
        boolean refused = false;
        try { SetFromMap.of(new HashMap<>(Map.of(1, true))); } catch (IllegalArgumentException e) { refused = true; }
        same(refused, true, "non-empty map");
        System.out.println("ok");
    }
}
