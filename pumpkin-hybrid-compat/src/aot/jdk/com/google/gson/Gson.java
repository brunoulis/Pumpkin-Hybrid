/*
 * Gson's `Gson` as the general frontend models it, for a mod compiled against the server's
 * classes (Minecraft ships Gson): `toJson` of maps, lists, strings, numbers, booleans and enums
 * (by name), written as Gson writes them (HTML-safe escapes unless `disableHtmlEscaping`,
 * `setPrettyPrinting`'s two spaces), and `fromJson` of an object, whose integral numbers come
 * back as `Integer` and the rest as `Double`, into a map in the file's order, as Gson's
 * `LinkedTreeMap`, and arrays into `ArrayList`s. Objects of the JAR's classes bind through the
 * `gson$read`, `gson$from` and `gson$fields` methods the frontend writes into them
 * (`gson_bindings`), which `excludeFieldsWithoutExposeAnnotation` limits to `@Expose` fields.
 * Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/com/google/gson/{,reflect/}*.java
 *     src/aot/jdk/pumpkin/library/GsonFields.java
 * shortcut: only the JSON a config holds; other types throw.
 */
package com.google.gson;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public final class Gson {
    private final boolean pretty;
    private final boolean escapeHtml;
    private final boolean exposedOnly;

    public Gson() {
        this(false, true, false);
    }

    Gson(boolean pretty, boolean escapeHtml, boolean exposedOnly) {
        this.pretty = pretty;
        this.escapeHtml = escapeHtml;
        this.exposedOnly = exposedOnly;
    }

    /** Whether the bound objects read and write only their `@Expose` fields. */
    public boolean exposedOnly() {
        return exposedOnly;
    }

    public String toJson(Object source) {
        StringBuilder out = new StringBuilder();
        write(out, source, 0);
        return out.toString();
    }

    public void toJson(Object source, Appendable writer) {
        if (!(writer instanceof java.io.Writer)) {
            throw new UnsupportedOperationException("Appendable");
        }
        try {
            ((java.io.Writer) writer).write(toJson(source));
        } catch (java.io.IOException e) {
            throw new RuntimeException(e);
        }
    }

    private void write(StringBuilder out, Object value, int depth) {
        if (value == null) {
            out.append("null");
        } else if (value instanceof String) {
            quote(out, (String) value, escapeHtml);
        } else if (value instanceof Enum) {
            quote(out, ((Enum<?>) value).name(), escapeHtml);
        } else if (value instanceof Integer || value instanceof Long || value instanceof Boolean
                || value instanceof Short || value instanceof Byte) {
            out.append(value.toString());
        } else if (value instanceof Double || value instanceof Float) {
            out.append(value.toString());
        } else if (value instanceof Map) {
            Map<?, ?> map = (Map<?, ?>) value;
            if (map.isEmpty()) {
                out.append("{}");
                return;
            }
            out.append('{');
            boolean first = true;
            for (Map.Entry<?, ?> entry : map.entrySet()) {
                if (!first) {
                    out.append(',');
                }
                first = false;
                newline(out, depth + 1);
                quote(out, String.valueOf(entry.getKey()), escapeHtml);
                out.append(pretty ? ": " : ":");
                write(out, entry.getValue(), depth + 1);
            }
            newline(out, depth);
            out.append('}');
        } else if (value instanceof List) {
            List<?> list = (List<?>) value;
            if (list.isEmpty()) {
                out.append("[]");
                return;
            }
            out.append('[');
            for (int i = 0; i < list.size(); i++) {
                if (i > 0) {
                    out.append(',');
                }
                newline(out, depth + 1);
                write(out, list.get(i), depth + 1);
            }
            newline(out, depth);
            out.append(']');
        } else if (value instanceof pumpkin.library.GsonFields) {
            // Last: with no class of the JAR bound, the frontend refuses this interface.
            write(out, ((pumpkin.library.GsonFields) value).gson$fields(exposedOnly), depth);
        } else {
            throw new UnsupportedOperationException("toJson");
        }
    }

    private void newline(StringBuilder out, int depth) {
        if (pretty) {
            out.append('\n');
            for (int i = 0; i < depth; i++) {
                out.append("  ");
            }
        }
    }

    /** Gson's `JsonWriter.string`, with its HTML-safe replacements when `html`. */
    private static void quote(StringBuilder out, String text, boolean html) {
        out.append('"');
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            switch (c) {
                case '"' -> out.append("\\\"");
                case '\\' -> out.append("\\\\");
                case '\t' -> out.append("\\t");
                case '\b' -> out.append("\\b");
                case '\n' -> out.append("\\n");
                case '\r' -> out.append("\\r");
                case '\f' -> out.append("\\f");
                default -> {
                    if (c < 0x20 || c == '\u2028' || c == '\u2029'
                            || html && (c == '<' || c == '>' || c == '&' || c == '=' || c == '\'')) {
                        unicode(out, c);
                    } else {
                        out.append(c);
                    }
                }
            }
        }
        out.append('"');
    }

    private static void unicode(StringBuilder out, char c) {
        String hex = "0123456789abcdef";
        out.append("\\u");
        for (int shift = 12; shift >= 0; shift -= 4) {
            out.append(hex.charAt((c >> shift) & 15));
        }
    }

    /** The JSON object a reflective `fromJson` binds, or null for an empty document. */
    @SuppressWarnings("unchecked")
    public Map<String, Object> fromJsonObject(java.io.Reader json) {
        Object value = parse(json);
        if (value != null && !(value instanceof Map)) {
            throw new UnsupportedOperationException("fromJson");
        }
        return (Map<String, Object>) value;
    }

    /** What `gson$read` returns: Gson gives null for an empty document. */
    public static Object orNull(Map<String, Object> json, Object bound) {
        return json == null ? null : bound;
    }

    /** `gson$fields` leaves nulls out, as `JsonWriter` does without `serializeNulls`. */
    public static void putField(Map<String, Object> fields, String name, Object value) {
        if (value != null) {
            fields.put(name, value);
        }
    }

    /** A field keeps its constructor's value when the JSON has no value for it, or null. */
    private static Object member(Map<String, Object> json, String name) {
        return json == null ? null : json.get(name);
    }

    public static boolean bindBoolean(Map<String, Object> json, String name, boolean current) {
        Object value = member(json, name);
        if (value == null) {
            return current;
        }
        if (value instanceof Boolean) {
            return (Boolean) value;
        }
        throw new UnsupportedOperationException("fromJson");
    }

    public static int bindInt(Map<String, Object> json, String name, int current) {
        Object value = member(json, name);
        if (value == null) {
            return current;
        }
        if (value instanceof Integer) {
            return (Integer) value;
        }
        throw new UnsupportedOperationException("fromJson");
    }

    public static long bindLong(Map<String, Object> json, String name, long current) {
        Object value = member(json, name);
        return value == null ? current : bindInt(json, name, 0);
    }

    public static double bindDouble(Map<String, Object> json, String name, double current) {
        Object value = member(json, name);
        if (value instanceof Double) {
            return (Double) value;
        }
        return value == null ? current : bindInt(json, name, 0);
    }

    public static float bindFloat(Map<String, Object> json, String name, float current) {
        Object value = member(json, name);
        if (value instanceof Double) {
            return (float) (double) (Double) value;
        }
        return value == null ? current : bindInt(json, name, 0);
    }

    /** An enum field's constant name in the JSON, or null to keep the field. */
    public static String enumName(Map<String, Object> json, String name) {
        Object value = member(json, name);
        return value == null ? null : value.toString();
    }

    /** A list field: the JSON's array, or the field's value without one. */
    public static Object bindList(Map<String, Object> json, String name, Object current) {
        Object value = member(json, name);
        if (value == null) {
            return current;
        }
        if (value instanceof List) {
            return value;
        }
        throw new UnsupportedOperationException("fromJson");
    }

    /** A map field: the JSON's object, or the field's value without one. */
    public static Object bindMap(Map<String, Object> json, String name, Object current) {
        Object value = member(json, name);
        return value == null ? current : child(json, name);
    }

    /** The JSON object of a field, or null without one. */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> child(Map<String, Object> json, String name) {
        Object value = member(json, name);
        if (value != null && !(value instanceof Map)) {
            throw new UnsupportedOperationException("fromJson");
        }
        return (Map<String, Object>) value;
    }

    /** Gson's `STRING` adapter also reads numbers and booleans as their text. */
    public static String bindString(Map<String, Object> json, String name, String current) {
        Object value = member(json, name);
        return value == null ? current : value.toString();
    }

    @SuppressWarnings("unchecked")
    public <T> T fromJson(java.io.Reader json, java.lang.reflect.Type type) {
        return (T) parse(json);
    }

    /** As from a reader. */
    @SuppressWarnings("unchecked")
    public <T> T fromJson(String json, java.lang.reflect.Type type) {
        if (json == null) {
            return null;
        }
        return (T) parseText(json);
    }

    private static Object parse(java.io.Reader json) {
        StringBuilder text = new StringBuilder();
        try {
            for (int c = json.read(); c != -1; c = json.read()) {
                text.append((char) c);
            }
        } catch (java.io.IOException e) {
            throw new RuntimeException(e);
        }
        return parseText(text.toString());
    }

    private static Object parseText(String text) {
        Parser parser = new Parser(text);
        parser.skip();
        if (parser.at == parser.text.length()) {
            return null;
        }
        Object value = parser.value();
        parser.skip();
        if (parser.at != parser.text.length()) {
            throw new UnsupportedOperationException("fromJson");
        }
        return value;
    }

    private static final class Parser {
        final String text;
        int at;

        Parser(String text) {
            this.text = text;
        }

        void skip() {
            while (at < text.length() && " \t\r\n".indexOf(text.charAt(at)) >= 0) {
                at++;
            }
        }

        void expect(char c) {
            skip();
            if (at >= text.length() || text.charAt(at) != c) {
                throw new UnsupportedOperationException("fromJson");
            }
            at++;
        }

        Object value() {
            skip();
            if (at >= text.length()) {
                throw new UnsupportedOperationException("fromJson");
            }
            char c = text.charAt(at);
            if (c == '{') {
                at++;
                Map<String, Object> map = new LinkedHashMap<>();
                skip();
                if (at < text.length() && text.charAt(at) == '}') {
                    at++;
                    return map;
                }
                while (true) {
                    skip();
                    String key = string();
                    expect(':');
                    map.put(key, value());
                    skip();
                    if (at < text.length() && text.charAt(at) == ',') {
                        at++;
                        continue;
                    }
                    expect('}');
                    return map;
                }
            }
            if (c == '"') {
                return string();
            }
            if (c == '[') {
                at++;
                List<Object> list = new ArrayList<>();
                skip();
                if (at < text.length() && text.charAt(at) == ']') {
                    at++;
                    return list;
                }
                while (true) {
                    list.add(value());
                    skip();
                    if (at < text.length() && text.charAt(at) == ',') {
                        at++;
                        continue;
                    }
                    expect(']');
                    return list;
                }
            }
            if (text.startsWith("true", at) || text.startsWith("false", at)) {
                boolean value = text.charAt(at) == 't';
                at += value ? 4 : 5;
                return value;
            }
            if (text.startsWith("null", at)) {
                at += 4;
                return null;
            }
            int start = at;
            boolean integral = true;
            while (at < text.length() && "+-0123456789.eE".indexOf(text.charAt(at)) >= 0) {
                integral &= "0123456789-".indexOf(text.charAt(at)) >= 0;
                at++;
            }
            if (start == at) {
                throw new UnsupportedOperationException("fromJson");
            }
            if (!integral) {
                return Double.valueOf(Double.parseDouble(text.substring(start, at)));
            }
            return integer(text, start, at);
        }

        /** `Integer.parseInt` of a JSON integer, which Gson reads for an `Integer` value. */
        static Integer integer(String text, int start, int end) {
            boolean negative = text.charAt(start) == '-';
            long value = 0;
            int i = negative ? start + 1 : start;
            if (i == end) {
                throw new UnsupportedOperationException("fromJson");
            }
            for (; i < end; i++) {
                char c = text.charAt(i);
                if (c < '0' || c > '9') {
                    throw new UnsupportedOperationException("fromJson");
                }
                value = value * 10 + (c - '0');
                if (value > 2147483648L) {
                    throw new UnsupportedOperationException("fromJson");
                }
            }
            value = negative ? -value : value;
            if (value > Integer.MAX_VALUE) {
                throw new UnsupportedOperationException("fromJson");
            }
            return (int) value;
        }

        String string() {
            if (at >= text.length() || text.charAt(at) != '"') {
                throw new UnsupportedOperationException("fromJson");
            }
            at++;
            StringBuilder out = new StringBuilder();
            while (at < text.length() && text.charAt(at) != '"') {
                char c = text.charAt(at++);
                if (c == '\\') {
                    char e = text.charAt(at++);
                    switch (e) {
                        case 'n' -> out.append('\n');
                        case 't' -> out.append('\t');
                        case 'r' -> out.append('\r');
                        case 'b' -> out.append('\b');
                        case 'f' -> out.append('\f');
                        case 'u' -> {
                            int unit = 0;
                            for (int end = at + 4; at < end; at++) {
                                unit = unit * 16 + "0123456789abcdef".indexOf(Character.toLowerCase(text.charAt(at)));
                            }
                            out.append((char) unit);
                        }
                        default -> out.append(e);
                    }
                } else {
                    out.append(c);
                }
            }
            at++;
            return out.toString();
        }
    }
}
