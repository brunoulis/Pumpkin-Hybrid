/*
 * The general frontend's `java.io` reading streams over the host's `HostFiles.read`, for a
 * JAR that builds its own readers (Forge's `Configuration`): `Reader`, `BufferedReader`,
 * `InputStreamReader`, `InputStream`, `FileInputStream` and `PushbackInputStream`, with the
 * JDK's behaviour for what they implement. Compiled into `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> src/aot/jdk/java/io/*.java
 */
package java.io;

public abstract class Reader implements Closeable {
    protected Reader() {}

    public abstract int read(char[] buffer, int offset, int length) throws IOException;

    public abstract void close() throws IOException;

    public int read() throws IOException {
        char[] one = new char[1];
        return read(one, 0, 1) == -1 ? -1 : one[0];
    }

    public int read(char[] buffer) throws IOException {
        return read(buffer, 0, buffer.length);
    }
}
