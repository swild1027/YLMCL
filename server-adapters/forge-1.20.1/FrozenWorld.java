package org.ylmcl.capture;

import java.io.IOException;
import java.nio.file.*;
import java.nio.file.attribute.BasicFileAttributes;

/** Called synchronously on the tick thread, after the game's flushing save.
 * No hard links: writing the live world cannot modify the resulting view. */
final class FrozenWorld {
    static void discardPartial(Path building) throws IOException {
        if (Files.notExists(building, LinkOption.NOFOLLOW_LINKS)) return;
        Files.walkFileTree(building, new SimpleFileVisitor<>() {
            @Override public FileVisitResult preVisitDirectory(Path dir, BasicFileAttributes attrs) throws IOException {
                if (!dir.equals(dir.toRealPath())) throw new IOException("Redirected staging directory");
                return FileVisitResult.CONTINUE;
            }
            @Override public FileVisitResult visitFile(Path file, BasicFileAttributes attrs) throws IOException {
                Files.delete(file);
                return FileVisitResult.CONTINUE;
            }
            @Override public FileVisitResult postVisitDirectory(Path dir, IOException error) throws IOException {
                if (error != null) throw error;
                Files.delete(dir);
                return FileVisitResult.CONTINUE;
            }
        });
    }
    static void publish(Path world, Path job, long deadline) throws IOException {
        if (!world.equals(world.toRealPath()) ||
            !Files.isRegularFile(world.resolve("level.dat"), LinkOption.NOFOLLOW_LINKS))
            throw new IOException("Missing or redirected world");
        Path building = Files.createDirectory(job.resolve("building"));
        Path copy = building.resolve(world.getFileName());
        int entries = walk(world, copy, false, deadline);
        // Directory enumeration can return stale sizes for open Windows region files.
        // Confirm actual bytes AND membership, not cached directory mtimes.
        if (walk(world, copy, true, deadline) != entries) throw new IOException("World entries changed");
        checkTime(deadline);
        Files.move(building, job.resolve("ready"), StandardCopyOption.ATOMIC_MOVE);
    }

    private static void checkTime(long deadline) throws IOException {
        if (System.nanoTime() - deadline >= 0) throw new IOException("Capture pause budget exceeded");
    }

    private static int walk(Path world, Path copy, boolean verify, long deadline) throws IOException {
        byte[] buffer = new byte[256 * 1024], second = new byte[buffer.length];
        int[] entries = {0};
        Files.walkFileTree(world, new SimpleFileVisitor<>() {
            private void check(Path source) throws IOException {
                checkTime(deadline);
                if (!source.equals(source.toRealPath())) throw new IOException("Redirected world entry: " + source);
            }

            @Override public FileVisitResult preVisitDirectory(Path source, BasicFileAttributes attrs) throws IOException {
                check(source);
                Path target = copy.resolve(world.relativize(source));
                if (!verify) Files.createDirectory(target);
                else if (!Files.isDirectory(target, LinkOption.NOFOLLOW_LINKS)) throw new IOException("World directories changed");
                entries[0]++;
                return FileVisitResult.CONTINUE;
            }

            @Override public FileVisitResult visitFile(Path source, BasicFileAttributes attrs) throws IOException {
                check(source);
                if (!attrs.isRegularFile()) throw new IOException("Non-regular world entry: " + source);
                if (source.equals(world.resolve("session.lock"))) return FileVisitResult.CONTINUE;
                Path target = copy.resolve(world.relativize(source));
                entries[0]++;
                if (verify) {
                    try (var in = Files.newInputStream(source, LinkOption.NOFOLLOW_LINKS);
                         var saved = Files.newInputStream(target, LinkOption.NOFOLLOW_LINKS)) {
                        int n;
                        do {
                            checkTime(deadline);
                            n = in.readNBytes(buffer, 0, buffer.length);
                            if (saved.readNBytes(second, 0, second.length) != n ||
                                    !java.util.Arrays.equals(buffer, 0, n, second, 0, n))
                                throw new IOException("World changed during capture: " + source);
                        } while (n != 0);
                    }
                } else try (var in = Files.newInputStream(source, LinkOption.NOFOLLOW_LINKS);
                            var out = Files.newOutputStream(target, StandardOpenOption.CREATE_NEW)) {
                    int n;
                    while ((n = in.read(buffer)) != -1) {
                        checkTime(deadline);
                        out.write(buffer, 0, n);
                    }
                }
                return FileVisitResult.CONTINUE;
            }
        });
        return entries[0];
    }
}
