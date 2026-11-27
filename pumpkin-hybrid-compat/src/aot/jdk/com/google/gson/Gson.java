/*
 * Gson's `Gson` as the general frontend models it, for a mod compiled against the server's
 * classes (Minecraft ships Gson): `toJson` of maps, strings, numbers and booleans, written as
 * Gson writes them (HTML-safe escapes, `setPrettyPrinting`'s two spaces), and `fromJson` of an
 * object, whose integral numbers come back as `Integer` and the rest as `Double`, into a map in
 * the file's order, as Gson's `LinkedTreeMap`. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/com/google/gson/{,reflect/}*.java
 * shortcut: only the JSON a config map holds; arrays and other types throw.
 */
package com.google.gson;

import java.util.LinkedHashMap;
import java.util.Map;

public final class Gson {
    private final boolean pretty;

    public Gson() {
        this(false);
    }

    Gson(boolean pretty) {
        this.pretty = pretty;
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
            quote(out, (String) value);
        } else if (value instanceof Integer || value instanceof Long || value instanceof Boolean
                || value instanceof Short || value instanceof Byte) {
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
                quote(out, String.valueOf(entry.getKey()));
                out.append(pretty ? ": " : ":");
                write(out, entry.getValue(), depth + 1);
            }
            newline(out, depth);
            out.append('}');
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

    /** Gson's `JsonWriter.string` with its default HTML-safe replacements. */
    private static void quote(StringBuilder out, String text) {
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
                case '<', '>', '&', '=', '\'', ' ', ' ' -> unicode(out, c);
                default -> {
                    if (c < 0x20) {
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

    @SuppressWarnings("unchecked")
    public <T> T fromJson(java.io.Reader json, java.lang.reflect.Type type) {
        StringBuilder text = new StringBuilder();
        try {
            for (int c = json.read(); c != -1; c = json.read()) {
                text.append((char) c);
            }
        } catch (java.io.IOException e) {
            throw new RuntimeException(e);
        }
        Parser parser = new Parser(text.toString());
        parser.skip();
        if (parser.at == parser.text.length()) {
            return null;
        }
        Object value = parser.value();
        parser.skip();
        if (parser.at != parser.text.length()) {
            throw new UnsupportedOperationException("fromJson");
        }
        return (T) value;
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
            if (start == at || !integral) {
                throw new UnsupportedOperationException("fromJson");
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
