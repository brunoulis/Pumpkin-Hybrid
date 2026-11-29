/* See `Reader.java`. */
package java.io;

public abstract class InputStream implements Closeable {
    public InputStream() {}

    public abstract int read() throws IOException;

    public int read(byte[] buffer, int offset, int length) throws IOException {
        if (length == 0) {
            return 0;
        }
        int c = read();
        if (c == -1) {
            return -1;
        }
        buffer[offset] = (byte) c;
        int count = 1;
        while (count < length) {
            c = read();
            if (c == -1) {
                break;
            }
            buffer[offset + count++] = (byte) c;
        }
        return count;
    }

    public int read(byte[] buffer) throws IOException {
        return read(buffer, 0, buffer.length);
    }

    public void close() throws IOException {}
}
