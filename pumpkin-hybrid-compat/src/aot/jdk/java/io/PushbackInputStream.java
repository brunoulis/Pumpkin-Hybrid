/* See `Reader.java`. */
package java.io;

public class PushbackInputStream extends InputStream {
    private final InputStream in;
    private final byte[] back;
    private int position;

    public PushbackInputStream(InputStream in, int size) {
        if (size <= 0) {
            throw new IllegalArgumentException("size <= 0");
        }
        this.in = in;
        this.back = new byte[size];
        this.position = size;
    }

    @Override
    public int read() throws IOException {
        if (position < back.length) {
            return back[position++] & 0xff;
        }
        return in.read();
    }

    public void unread(byte[] bytes, int offset, int length) throws IOException {
        if (length > position) {
            throw new IOException("Push back buffer is full");
        }
        position -= length;
        for (int i = 0; i < length; i++) {
            back[position + i] = bytes[offset + i];
        }
    }

    @Override
    public void close() throws IOException {
        in.close();
    }
}
