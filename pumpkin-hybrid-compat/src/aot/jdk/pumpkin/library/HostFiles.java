/*
 * The host's file primitives under the general frontend's `java.io` streams: a file's bytes as
 * a string of chars 0-255, and their replacement. The server keeps both inside its directory.
 * No class file of it is compiled: its calls are the server's. Kept here as the contract.
 */
package pumpkin.library;

import java.io.File;
import java.nio.file.Path;

public final class HostFiles {
    private HostFiles() {}

    /** The file's bytes, one char each; `null` when it cannot be read. */
    public static native String read(File file);

    /** Writes the bytes, one per char; `false` when it cannot. */
    public static native boolean write(File file, String bytes);

    /**
     * The entries of a directory whose names match a glob of literal characters and `*`, in
     * the order the file system lists them; `null` when it cannot be listed.
     */
    public static native Path[] list(Path directory, String glob);

    /** The files of a directory, as `File.listFiles()` gives them; `null` when it is none. */
    public static native File[] files(File directory);
}
