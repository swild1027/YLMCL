package org.ylmcl.capture;

import java.io.*;
import java.nio.ByteBuffer;
import java.nio.file.*;
import java.nio.file.attribute.BasicFileAttributes;
import java.util.*;
import java.security.MessageDigest;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.*;

final class FrozenView {
  // Per request, not per dimension and pass. ByteBuffer.equals compares
  // only the valid range and uses the VM's bulk mismatch on modern Java.
  private final Buffers main = new Buffers();
  private final byte[] a = main.a;
  private Buffers companion;
  private Future<byte[]> pending;
  private Path pendingFile;
  private ExecutorService worker;
  private int largeFiles;
  long copiedAt;
  long verifiedAt;
  long bytes;
  private final Map<Path, byte[]> leaves = new HashMap<>();
  private Path building;

  private static MessageDigest digest() {
    try {
      return MessageDigest.getInstance("SHA-256");
    } catch (java.security.NoSuchAlgorithmException impossible) {
      throw new IllegalStateException(impossible);
    }
  }

  private MessageDigest leaf(Path path, boolean directory) {
    MessageDigest hash = digest();
    hash.update(building.relativize(path).toString().replace(File.separatorChar, '/')
        .getBytes(StandardCharsets.UTF_8));
    hash.update((byte) 0);
    hash.update((byte) (directory ? 'd' : 'f'));
    return hash;
  }

  private void overlay(Path path) throws IOException {
    for (Path p = path.getParent(); !p.equals(building) && !leaves.containsKey(p); p = p.getParent())
      leaves.put(p, leaf(p, true).digest());
    MessageDigest h = leaf(path, false);
    try (InputStream in = Files.newInputStream(path, LinkOption.NOFOLLOW_LINKS)) {
      int n;
      while ((n = in.read(a)) != -1) h.update(a, 0, n);
    }
    leaves.put(path, h.digest());
  }

  // The suite folds the same leaves while rustic consumes the staging files.
  String seal(String metadata) {
    List<byte[]> ordered = new ArrayList<>(leaves.values());
    ordered.sort((x, y) -> {
      for (int i = 0; i < x.length; i++)
        if (x[i] != y[i]) return (x[i] & 255) - (y[i] & 255);
      return 0;
    });
    MessageDigest h = digest();
    h.update(metadata.getBytes(StandardCharsets.UTF_8));
    for (byte[] row : ordered) h.update(row);
    StringBuilder s = new StringBuilder();
    for (byte v : h.digest()) s.append(Integer.toHexString(256 + (v & 255)).substring(1));
    return s.toString();
  }

  void capture(List<Path> roots, Path job, long deadline, AssetCapture assets)
      throws Exception {
    building = Files.createDirectory(job.resolve("building"));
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
      }
    }
    copiedAt = System.nanoTime();
    try {
      for (Path root : roots)
        verified += walk(root, building.resolve(root.getFileName()), true, deadline);
      if (hasUsers) verified += walk(assets.ledger, ledgerCopy, true, deadline);
      else if (assets.ledger != null && !Files.notExists(assets.ledger, LinkOption.NOFOLLOW_LINKS))
        throw new IOException("Ledger changed during capture");
      finish(deadline);
    } finally {
      if (worker != null) worker.shutdownNow();
    }
    if (verified != copied) throw new IOException("World entries changed");
    verifiedAt = System.nanoTime();
    for (Path changed : assets.writeCachedStores(building.resolve(assets.world.getFileName()), deadline))
      overlay(changed);
    checkTime(deadline);
  }

  private static void checkTime(long deadline) throws IOException {
    if (System.nanoTime() - deadline >= 0 || Thread.currentThread().isInterrupted())
      throw new IOException("Capture interrupted or pause budget exceeded");
  }

  private static final class Buffers {
    final byte[] a = new byte[256 * 1024], b = new byte[a.length];
    final ByteBuffer left = ByteBuffer.wrap(a), right = ByteBuffer.wrap(b);

    byte[] verify(Path path, Path out, MessageDigest hash, long deadline) throws IOException {
      try (InputStream in = Files.newInputStream(path, LinkOption.NOFOLLOW_LINKS);
           DataInputStream copy = new DataInputStream(Files.newInputStream(out, LinkOption.NOFOLLOW_LINKS))) {
        int n;
        while ((n = in.read(a)) != -1) {
          checkTime(deadline);
          copy.readFully(b, 0, n);
          left.limit(n);
          right.limit(n);
          if (!left.equals(right)) throw new IOException("World changed: " + path);
          hash.update(a, 0, n);
        }
        if (copy.read() != -1) throw new IOException("World length changed: " + path);
        return hash.digest();
      }
    }
  }

  private void finish(long deadline) throws IOException {
    if (pending == null) return;
    try {
      leaves.put(pendingFile, pending.get(Math.max(1,deadline-System.nanoTime()), TimeUnit.NANOSECONDS));
      pending = null;
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
      throw new IOException("Verification interrupted",e);
    } catch (TimeoutException e) {
      throw new IOException("Verification exceeded the pause budget", e);
    } catch (ExecutionException e) {
      throw new IOException("World verification failed", e.getCause());
    }
  }

  // At most one additional, read-only verifier and one outstanding file.
  // Keep the directory walk, game calls, staging writes and publication serial.
  private void verifyFile(Path path, Path out, long size, long deadline) throws IOException {
    if (pending != null && pending.isDone()) finish(deadline);
    if (pending == null && largeFiles >= 2 && bytes >= (16L << 20) && size >= (256L << 10)
        && Runtime.getRuntime().availableProcessors() > 1) {
      if (worker == null) {
        companion = new Buffers();
        worker = Executors.newSingleThreadExecutor(r -> {
          Thread t = new Thread(r, "YLMCL frozen view verifier");
          t.setDaemon(true);
          return t;
        });
      }
      pendingFile = out;
      pending = worker.submit(() -> companion.verify(path, out, leaf(out, false), deadline));
    } else leaves.put(out, main.verify(path, out, leaf(out, false), deadline));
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
            if (verify) leaves.put(out, leaf(out, true).digest());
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
            if (!verify && attrs.size() >= (256L << 10)) largeFiles++;
            if (verify) verifyFile(path, out, attrs.size(), deadline);
            else try (InputStream in = Files.newInputStream(path, LinkOption.NOFOLLOW_LINKS);
                      OutputStream copy = Files.newOutputStream(out, StandardOpenOption.CREATE_NEW)) {
              int n;
              while ((n = in.read(a)) != -1) {
                checkTime(deadline);
                copy.write(a, 0, n);
                bytes += n;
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
