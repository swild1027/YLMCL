package org.ylmcl.capture;

import java.io.IOException;
import java.lang.instrument.Instrumentation;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.List;
import java.util.concurrent.*;

/**
 * Startup-only, local save observation. No sockets or dynamic attachment.
 */
public final class Agent {
  public static void premain(String arg, Instrumentation instrumentation) {
    try {
      if (arg.startsWith("\\\\?\\") && arg.substring(4).matches("[A-Za-z]:\\\\.*"))
        arg = arg.substring(4);
      final Path session = Paths.get(arg).toRealPath();
      instrumentation.addTransformer(new SaveObserver());
      Thread worker = new Thread(() -> run(session, instrumentation), "YLMCL capture coordinator");
      worker.setDaemon(true);
      worker.start();
    } catch (Exception ex) {
      System.err.println("YLMCL capture unavailable: " + ex);
    }
  }

  private static void run(Path session, Instrumentation instrumentation) {
    try {
      Bindings api = null;
      // Long modpack startups need not complete within an arbitrary boot deadline.
      for (int attempts = 0; api == null; attempts++) {
        Thread.sleep(attempts < 45 ? 1000 : 5000);
        api = Bindings.discover(instrumentation);
      }
      final Bindings server = api;
      boolean confirmed = false;
      for (; ; ) {
        Thread.sleep(200);
        if (confirmed && Files.notExists(session.resolve("request"), LinkOption.NOFOLLOW_LINKS))
          continue;
        final boolean probe = !confirmed;
        final List<Class<?>> providers =
            probe ? java.util.Collections.emptyList() : AssetCapture.providers(instrumentation);
        FutureTask<Boolean> task =
            new FutureTask<>(
                () -> {
                  if (!server.betweenTicks()) return false;
                  List<Path> roots = server.worlds();
                  if (session.startsWith(roots.get(0).getParent()))
                    throw new IOException("Overlapping session");
                  for (Path root : roots)
                    if (!Files.isRegularFile(
                        root.resolve("level.dat"), LinkOption.NOFOLLOW_LINKS)) {
                      // A brand new world may not have saved level.dat yet. The flush below creates
                      // it.
                      if (!Files.isDirectory(root, LinkOption.NOFOLLOW_LINKS)) return false;
                    }
                  if (probe) {
                    new SaveProof(server, roots);
                    publish(session, "world-roots", paths(roots));
                    publish(session, "protocol", "save-v2");
                    publish(session, "capable", server.platform);
                  } else capture(session, server, roots, providers);
                  return true;
                });
        server.executor.execute(task);
        if (task.get()) confirmed = true;
      }
    } catch (Exception | LinkageError ex) {
      try {
        publish(session, "unavailable", String.valueOf(ex.getCause() != null ? ex.getCause() : ex));
      } catch (IOException ignored) {
      }
      System.err.println("YLMCL capture unavailable: " + ex);
    }
  }

  private static void capture(
      Path session, Bindings server, List<Path> roots, List<Class<?>> providers)
      throws IOException {
    Path request = session.resolve("request");
    if (!Files.isRegularFile(request, LinkOption.NOFOLLOW_LINKS) || Files.size(request) != 32)
      throw new IOException("Invalid request");
    String id = new String(Files.readAllBytes(request), StandardCharsets.US_ASCII);
    if (!id.matches("[0-9a-f]{32}")) throw new IOException("Invalid task ID");
    Path job = Files.createDirectory(session.resolve(id));
    Path claimed = Files.move(request, job.resolve("claimed"), StandardCopyOption.ATOMIC_MOVE);
    try {
      long age = System.currentTimeMillis() - Files.getLastModifiedTime(claimed).toMillis();
      if (age < -1000 || age > 15000)
        throw new IOException("Request expired before a safe save boundary");
      long start = System.nanoTime();
      long deadline = start + TimeUnit.SECONDS.toNanos(5);
      SaveProof proof = new SaveProof(server, roots);
      AssetCapture assets = AssetCapture.discover(providers, server.server, roots.get(0));
      assets.drain(deadline);
      proof.save(deadline);
      long saved = System.nanoTime();
      assets.drain(deadline);
      if (!roots.equals(server.worlds())) throw new IOException("Loaded world set changed");
      String stamp = Long.toString(System.currentTimeMillis());
      Files.write(
          job.resolve("captured-ms"),
          stamp.getBytes(StandardCharsets.UTF_8),
          StandardOpenOption.CREATE_NEW);
      publish(job, "origins", paths(roots));
      publish(job, "asset-scope", assets.receipt());
      long copying = System.nanoTime();
      FrozenView view = new FrozenView();
      view.capture(roots, job, deadline, assets);
      proof.verify(job.resolve("building"), deadline);
      String header = proof.receipt(id);
      publish(job, "save-proof", header + ":" +
          view.seal(header + "\n" + stamp + "\n" + paths(roots) + assets.receipt() + "\n"));
      proof.stable();
      if (System.nanoTime() - deadline >= 0) throw new IOException("Capture pause budget exceeded");
      Files.move(job.resolve("building"), job.resolve("ready"), StandardCopyOption.ATOMIC_MOVE);
      long ready = System.nanoTime();
      System.out.println(
          "YLMCL capture "
              + id
              + " ready; save + copy "
              + TimeUnit.NANOSECONDS.toMillis(ready - start)
              + " ms; save=" + (saved - start) / 1000000
              + " prepare=" + (copying - saved) / 1000000
              + " copy=" + (view.copiedAt - copying) / 1000000
              + " verify=" + (view.verifiedAt - view.copiedAt) / 1000000
              + " publish=" + (ready - view.verifiedAt) / 1000000
              + " ms; copiedBytes=" + view.bytes + " regionOps=" + proof.regionCount());
    } catch (Exception | LinkageError ex) {
      publish(job, "failed", String.valueOf(ex.getCause() != null ? ex.getCause() : ex));
      // A failed writer may have cleared its dirty flag. Do not re-enable
      // this session just because a later request sees no outstanding writes.
      try {
        SaveTrace.boundary();
      } catch (IOException persistent) {
        publish(session, "unavailable", persistent.getMessage());
      }
      CompletableFuture.runAsync(
          () -> {
            try {
              FrozenView.discard(job.resolve("building"));
            } catch (IOException cleanup) {
              System.err.println(cleanup);
            }
          });
    } finally {
      SaveTrace.release();
    }
  }

  private static String paths(List<Path> roots) throws IOException {
    StringBuilder list = new StringBuilder();
    for (Path root : roots) {
      String s = root.toString();
      if (s.contains("\n") || s.contains("\r")) throw new IOException("Invalid world name");
      list.append(s).append('\n');
    }
    return list.toString();
  }

  private static void publish(Path dir, String name, String value) throws IOException {
    Path tmp = Files.createTempFile(dir, ".reply-", ".tmp");
    try {
      Files.write(tmp, value.getBytes(StandardCharsets.UTF_8));
      Files.move(tmp, dir.resolve(name), StandardCopyOption.ATOMIC_MOVE);
    } finally {
      Files.deleteIfExists(tmp);
    }
  }
}
