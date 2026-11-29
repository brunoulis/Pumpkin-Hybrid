/* `Map.of`; see `SetsOf.java`. */
package pumpkin.library;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;

public final class MapsOf {
    private MapsOf() {}

    private static void put(Map<Object, Object> map, Object key, Object value) {
        if (map.put(Objects.requireNonNull(key), Objects.requireNonNull(value)) != null) {
            throw new IllegalArgumentException("duplicate key: " + key);
        }
    }

    public static Map<Object, Object> of() {
        Map<Object, Object> map = new LinkedHashMap<>();
        
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0);
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0, Object k1, Object v1) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0); put(map, k1, v1);
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0, Object k1, Object v1, Object k2, Object v2) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0); put(map, k1, v1); put(map, k2, v2);
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0, Object k1, Object v1, Object k2, Object v2, Object k3, Object v3) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0); put(map, k1, v1); put(map, k2, v2); put(map, k3, v3);
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0, Object k1, Object v1, Object k2, Object v2, Object k3, Object v3, Object k4, Object v4) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0); put(map, k1, v1); put(map, k2, v2); put(map, k3, v3); put(map, k4, v4);
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0, Object k1, Object v1, Object k2, Object v2, Object k3, Object v3, Object k4, Object v4, Object k5, Object v5) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0); put(map, k1, v1); put(map, k2, v2); put(map, k3, v3); put(map, k4, v4); put(map, k5, v5);
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0, Object k1, Object v1, Object k2, Object v2, Object k3, Object v3, Object k4, Object v4, Object k5, Object v5, Object k6, Object v6) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0); put(map, k1, v1); put(map, k2, v2); put(map, k3, v3); put(map, k4, v4); put(map, k5, v5); put(map, k6, v6);
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0, Object k1, Object v1, Object k2, Object v2, Object k3, Object v3, Object k4, Object v4, Object k5, Object v5, Object k6, Object v6, Object k7, Object v7) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0); put(map, k1, v1); put(map, k2, v2); put(map, k3, v3); put(map, k4, v4); put(map, k5, v5); put(map, k6, v6); put(map, k7, v7);
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0, Object k1, Object v1, Object k2, Object v2, Object k3, Object v3, Object k4, Object v4, Object k5, Object v5, Object k6, Object v6, Object k7, Object v7, Object k8, Object v8) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0); put(map, k1, v1); put(map, k2, v2); put(map, k3, v3); put(map, k4, v4); put(map, k5, v5); put(map, k6, v6); put(map, k7, v7); put(map, k8, v8);
        return map;
    }
    public static Map<Object, Object> of(Object k0, Object v0, Object k1, Object v1, Object k2, Object v2, Object k3, Object v3, Object k4, Object v4, Object k5, Object v5, Object k6, Object v6, Object k7, Object v7, Object k8, Object v8, Object k9, Object v9) {
        Map<Object, Object> map = new LinkedHashMap<>();
        put(map, k0, v0); put(map, k1, v1); put(map, k2, v2); put(map, k3, v3); put(map, k4, v4); put(map, k5, v5); put(map, k6, v6); put(map, k7, v7); put(map, k8, v8); put(map, k9, v9);
        return map;
    }
}
