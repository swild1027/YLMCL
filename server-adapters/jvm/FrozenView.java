package org.ylmcl.capture;

import java.io.*;
import java.nio.ByteBuffer;
import java.nio.file.*;
import java.nio.file.attribute.BasicFileAttributes;
import java.util.List;

final class FrozenView {
  // Per request, not per dimension and pass. ByteBuffer.equals compares
  // only the valid range and uses the VM's bulk mismatch on modern Java.
  private final byte[] a = new byte[256 * 1024], b = new byte[a.length];
  private final ByteBuffer left = ByteBuffer.wrap(a), right = ByteBuffer.wrap(b);
  long copiedAt;
  long verifiedAt;
  long bytes;

  void capture(List<Path> roots, Path job, long deadline, AssetCapture assets)
      throws Exception {
    Path building = Files.createDirectory(job.resolve("building"));
    long copied = 0, verified = 0;
    for (Path root : roots) {
      if (!Files.isRegularFile(root.resolve("level.dat"), LinkOption.NOFOLLOW_LINKS))
        throw new IOException("Missing saved level.dat: " + root);
      copied += walk(root, building.resolve(root.getFileName()), false, deadline);
    }
    Path ledgerCopy = building.resolve(".ylmcl-beconomy-users");
    boolean hasUsers = false;
    if (assets.ledger != null) {
      Path p = assets.ledger;
      for (Path part = p; part != null; part = part.getParent()) {
        if (Files.exists(part, LinkOption.NOFOLLOW_LINKS) && !part.equals(part.toRealPath()))
          throw new IOException("Redirected BEconomy ledger");
      }
      if (!Files.notExists(p, LinkOption.NOFOLLOW_LINKS)) {
        copied += walk(p, ledgerCopy, false, deadline);
        hasUsers = true;
      } else Files.createDirectory(ledgerCopy);
    }
    copiedAt = System.nanoTime();
    for (Path root : roots)
      verified += walk(root, building.resolve(root.getFileName()), true, deadline);
    if (hasUsers) verified += walk(assets.ledger, ledgerCopy, true, deadline);
    else if (assets.ledger != null && !Files.notExists(assets.ledger, LinkOption.NOFOLLOW_LINKS))
      throw new IOException("Ledger changed during capture");
    if (verified != copied) throw new IOException("World entries changed");
    verifiedAt = System.nanoTime();
    assets.writeCachedStores(building.resolve(assets.world.getFileName()), deadline);
    checkTime(deadline);
    Files.move(building, job.resolve("ready"), StandardCopyOption.ATOMIC_MOVE);
  }

  private static void checkTime(long deadline) throws IOException {
    if (System.nanoTime() - deadline >= 0) throw new IOException("Capture pause budget exceeded");
  }

  private long walk(
      final Path root, final Path dest, final boolean verify, final long deadline)
      throws IOException {
    final long[] count = {0};
    Files.walkFileTree(
        root,
        new SimpleFileVisitor<Path>() {
          private void check(Path path) throws IOException {
            checkTime(deadline);
            if (!path.equals(path.toRealPath()))
              throw new IOException("Redirected world entry: " + path);
          }

          @Override
          public FileVisitResult preVisitDirectory(Path path, BasicFileAttributes attrs)
              throws IOException {
            check(path);
            Path out = dest.resolve(root.relativize(path));
            if (!verify) Files.createDirectory(out);
            else if (!Files.isDirectory(out, LinkOption.NOFOLLOW_LINKS))
              throw new IOException("World directories changed");
            count[0]++;
            return FileVisitResult.CONTINUE;
          }

          @Override
          public FileVisitResult visitFile(Path path, BasicFileAttributes attrs)
              throws IOException {
            check(path);
            if (!attrs.isRegularFile()) throw new IOException("Non-regular world entry: " + path);
            if (path.equals(root.resolve("session.lock"))) return FileVisitResult.CONTINUE;
            Path out = dest.resolve(root.relativize(path));
            try (InputStream in = Files.newInputStream(path, LinkOption.NOFOLLOW_LINKS)) {
              if (verify) {
                try (DataInputStream copy =
                    new DataInputStream(Files.newInputStream(out, LinkOption.NOFOLLOW_LINKS))) {
                  int n;
                  while ((n = in.read(a)) != -1) {
                    checkTime(deadline);
                    copy.readFully(b, 0, n);
                    left.limit(n);
                    right.limit(n);
                    if (!left.equals(right)) throw new IOException("World changed: " + path);
                  }
                  if (copy.read() != -1) throw new IOException("World length changed: " + path);
                }
              } else
                try (OutputStream copy =
                    Files.newOutputStream(out, StandardOpenOption.CREATE_NEW)) {
                  int n;
                  while ((n = in.read(a)) != -1) {
                    checkTime(deadline);
                    copy.write(a, 0, n);
                    bytes += n;
                  }
                }
            }
            count[0]++;
            return FileVisitResult.CONTINUE;
          }
        });
    return count[0];
  }

  static void discard(Path building) throws IOException {
    if (Files.notExists(building, LinkOption.NOFOLLOW_LINKS)) return;
    Files.walkFileTree(
        building,
        new SimpleFileVisitor<Path>() {
          @Override
          public FileVisitResult preVisitDirectory(Path dir, BasicFileAttributes attrs)
              throws IOException {
            if (!dir.equals(dir.toRealPath()))
              throw new IOException("Redirected staging directory");
            return FileVisitResult.CONTINUE;
          }

          @Override
          public FileVisitResult visitFile(Path path, BasicFileAttributes attrs)
              throws IOException {
            Files.delete(path);
            return FileVisitResult.CONTINUE;
          }

          @Override
          public FileVisitResult postVisitDirectory(Path path, IOException error)
              throws IOException {
            if (error != null) throw error;
            Files.delete(path);
            return FileVisitResult.CONTINUE;
          }
        });
  }
}
