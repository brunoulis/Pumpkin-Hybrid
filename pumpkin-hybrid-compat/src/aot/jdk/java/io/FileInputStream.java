/* See `Reader.java`: the file's bytes, read whole when it opens. */
package java.io;

public class FileInputStream extends InputStream {
    private final String bytes;
    private int next;

    public FileInputStream(File file) throws FileNotFoundException {
        String read = pumpkin.library.HostFiles.read(file);
        if (read == null) {
            throw new FileNotFoundException(String.valueOf(file));
        }
        bytes = read;
    }

    @Override
    public int read() {
        return next < bytes.length() ? bytes.charAt(next++) & 0xff : -1;
    }
}
