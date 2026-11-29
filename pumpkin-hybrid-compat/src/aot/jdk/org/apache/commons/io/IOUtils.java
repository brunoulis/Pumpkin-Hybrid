/*
 * commons-io's `IOUtils.closeQuietly`, as the library writes it: close, ignoring `null` and an
 * `IOException`. A JAR that brings commons-io compiles its own. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/org/apache/commons/io/IOUtils.java
 */
package org.apache.commons.io;

import java.io.Closeable;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.Reader;
import java.io.Writer;

public final class IOUtils {
    private IOUtils() {}

    public static void closeQuietly(Closeable closeable) {
        try {
            if (closeable != null) {
                closeable.close();
            }
        } catch (IOException ignored) {
            // Quietly, as the method's name says.
        }
    }

    public static void closeQuietly(Reader reader) {
        closeQuietly((Closeable) reader);
    }

    public static void closeQuietly(Writer writer) {
        closeQuietly((Closeable) writer);
    }

    public static void closeQuietly(InputStream input) {
        closeQuietly((Closeable) input);
    }

    public static void closeQuietly(OutputStream output) {
        closeQuietly((Closeable) output);
    }
}
