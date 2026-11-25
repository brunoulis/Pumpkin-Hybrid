package fixture;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

class Denied extends RuntimeException {
    Denied(String message) { super(message); }
}

public final class Printed {
    public static int lists(int n) {
        List<Object> values = new ArrayList<>();
        for (int i = 0; i < (n & 7); i++) values.add(i * n);
        List<Object> inner = new ArrayList<>();
        inner.add("in");
        inner.add(null);
        values.add(inner);
        if ((n & 8) != 0) values.add(values);
        String s = values.toString() + String.valueOf(new ArrayList<>());
        return s.hashCode() ^ s.length();
    }

    public static int maps(int n) {
        Map<String, Object> map = (n & 1) == 0 ? new HashMap<>() : new LinkedHashMap<>();
        for (int i = 0; i < (n & 15); i++) map.put("k" + (i * 3 % 7), i % 3 == 0 ? null : (Object) Double.valueOf(i / 4.0));
        Set<Integer> set = new HashSet<>();
        for (int i = 0; i < (n & 7); i++) set.add(i * 17);
        String s = map + "|" + map.keySet() + "|" + map.values() + "|" + map.entrySet() + "|" + set;
        return s.hashCode() ^ s.length();
    }

    public static int failures(int n) {
        RuntimeException e = switch (n & 3) {
            case 0 -> new IllegalStateException("bad state " + n);
            case 1 -> new IllegalArgumentException();
            case 2 -> new Denied("denied: " + n);
            default -> new UnsupportedOperationException((String) null);
        };
        return e.toString().hashCode();
    }

    /** A JVM exception's message is not reproduced: unsupported. */
    public static int raisedText(int n) {
        try {
            return 10 / (n & 1);
        } catch (ArithmeticException e) {
            return e.toString().length();
        }
    }
}
