package fixture;

import java.io.Closeable;
import java.nio.file.NoSuchFileException;

/** A file error a method throws and its caller catches as any `Exception`. */
public class FileErrors {
    static void fail(String path) throws NoSuchFileException {
        throw new NoSuchFileException(path);
    }

    /** The hash of what the caller saw, as the oracle compares integers. */
    public static int caught(String path) {
        try {
            fail(path);
            return 0;
        } catch (Exception e) {
            return (e.toString() + "|" + e.getMessage()).hashCode();
        }
    }

    static Closeable open(String path) throws NoSuchFileException {
        throw new NoSuchFileException(path);
    }

    public static int withResources(String path) {
        try (Closeable stream = open(path)) {
            return stream.hashCode();
        } catch (Exception e) {
            return e.toString().hashCode();
        }
    }
}
