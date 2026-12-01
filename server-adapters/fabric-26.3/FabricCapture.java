package org.ylmcl.capture;

import java.io.IOException;
import java.nio.file.*;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.level.storage.LevelResource;

/** Poll on the dedicated server thread, including while ordinary world ticks are paused. */
public final class FabricCapture {
    private static final System.Logger LOG = System.getLogger("ylmcl.capture");
    private Path session;
    private long nextPoll;

    public FabricCapture() {
        String path = System.getProperty("ylmcl.capture.session");
        if (path == null) return;
        try {
            if (path.startsWith("\\\\?\\") && path.substring(4).matches("[A-Za-z]:\\\\.*")) path = path.substring(4);
            session = Path.of(path).toRealPath();
        } catch (IOException | InvalidPathException e) {
            LOG.log(System.Logger.Level.ERROR, "Capture session unavailable", e);
        }
    }

    public void poll(MinecraftServer server) {
        long now = System.nanoTime();
        if (session == null || (nextPoll != 0 && now - nextPoll < 0)) return;
        nextPoll = now + TimeUnit.MILLISECONDS.toNanos(250);
        Path request = session.resolve("request");
        if (Files.notExists(request, LinkOption.NOFOLLOW_LINKS)) return;
        try {
            if (!Files.isRegularFile(request, LinkOption.NOFOLLOW_LINKS) || Files.size(request) != 32)
                throw new IOException("Invalid capture request");
            String id = Files.readString(request);
            if (!id.matches("[0-9a-f]{32}")) throw new IOException("Invalid capture ID");
            Path job = Files.createDirectory(session.resolve(id));
            Path claimed = Files.move(request, job.resolve("claimed"), StandardCopyOption.ATOMIC_MOVE);
            try {
                long age = System.currentTimeMillis() - Files.getLastModifiedTime(claimed).toMillis();
                if (age < -1000 || age > 15000) throw new IOException("Expired capture request");
                Path world = server.getWorldPath(LevelResource.ROOT).toAbsolutePath().normalize();
                if (session.startsWith(world.getParent()) || world.startsWith(session)) throw new IOException("Overlapping capture paths");
                long start = System.nanoTime();
                if (!server.saveEverything(true, true, true)) throw new IOException("World save failed");
                Files.writeString(job.resolve("origin"), world.toString(), StandardOpenOption.CREATE_NEW);
                Files.writeString(job.resolve("captured-ms"), Long.toString(System.currentTimeMillis()), StandardOpenOption.CREATE_NEW);
                FrozenWorld.publish(world, job, start + TimeUnit.SECONDS.toNanos(5));
                LOG.log(System.Logger.Level.INFO, "YLMCL capture " + id + " ready; save + copy " +
                    TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - start) + " ms");
            } catch (Exception ex) {
                Files.writeString(job.resolve("failed"), ex.toString(), StandardOpenOption.CREATE_NEW);
                CompletableFuture.runAsync(() -> {
                    try { FrozenWorld.discardPartial(job.resolve("building")); }
                    catch (IOException cleanup) { LOG.log(System.Logger.Level.WARNING, "Partial view retained", cleanup); }
                });
            }
        } catch (Exception ex) {
            session = null;
            LOG.log(System.Logger.Level.ERROR, "YLMCL capture disabled for this run", ex);
        }
    }
}
