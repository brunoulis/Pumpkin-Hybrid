/*
 * `Files.newDirectoryStream(dir, glob)` for a mod's classes: the entries the server lists
 * (`HostFiles.list`), iterated in the module. A call to it becomes `DirectoryListing.of`.
 * Compiled into `library/`, against `HostFiles`, by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/DirectoryListing.java src/aot/jdk/pumpkin/library/HostFiles.java
 */
package pumpkin.library;

import java.nio.file.DirectoryStream;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Iterator;

public final class DirectoryListing implements DirectoryStream<Path> {
    private final ArrayList<Path> entries = new ArrayList<>();
    private boolean iterated;

    private DirectoryListing() {}

    public static DirectoryStream<Path> of(Path directory, String glob) throws NoSuchFileException {
        Path[] listed = HostFiles.list(directory, glob);
        if (listed == null) {
            throw new NoSuchFileException(directory.toString());
        }
        DirectoryListing listing = new DirectoryListing();
        for (Path entry : listed) {
            listing.entries.add(entry);
        }
        return listing;
    }

    @Override
    public Iterator<Path> iterator() {
        if (iterated) {
            throw new IllegalStateException("Iterator already obtained");
        }
        iterated = true;
        return entries.iterator();
    }

    @Override
    public void close() {}
}
