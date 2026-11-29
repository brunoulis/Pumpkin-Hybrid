/* See `Writer.java`: the bytes reach the file when the stream is flushed or closed. */
package java.io;

public class FileOutputStream extends OutputStream {
    private final File file;
    private final StringBuilder bytes = new StringBuilder();

    public FileOutputStream(File file) throws FileNotFoundException {
        this.file = file;
        if (!pumpkin.library.HostFiles.write(file, "")) {
            throw new FileNotFoundException(String.valueOf(file));
        }
    }

    @Override
    public void write(int b) {
        bytes.append((char) (b & 0xff));
    }

    @Override
    public void flush() throws IOException {
        if (!pumpkin.library.HostFiles.write(file, bytes.toString())) {
            throw new IOException("write failed");
        }
    }

    @Override
    public void close() throws IOException {
        flush();
    }
}
