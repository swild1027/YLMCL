package org.ylmcl.capture;

import java.io.IOException;
import java.nio.file.*;
import java.util.concurrent.TimeUnit;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.level.storage.LevelResource;
import net.minecraftforge.common.MinecraftForge;
import net.minecraftforge.event.TickEvent;
import net.minecraftforge.eventbus.api.SubscribeEvent;
import net.minecraftforge.fml.common.Mod;
import com.mojang.logging.LogUtils;

/** Forge hook adapted from Advanced Backups (see LICENSE-AdvancedBackups).
 * Runtime SRG names here are specific to Minecraft 1.20.1. */
@Mod("ylmcl_capture")
public final class WorldCapture {
    private final Path session;
    private int ticks;
    private boolean disabled;

    public WorldCapture() {
        String setting = System.getProperty("ylmcl.capture.session");
        Path resolved = null;
        if (setting != null) try {
            // Rust canonicalizes local Windows paths; Java 17 rejects the verbatim prefix.
            if (setting.startsWith("\\\\?\\") && setting.substring(4).matches("[A-Za-z]:\\\\.*"))
                setting = setting.substring(4);
            resolved = Path.of(setting).toRealPath();
        } catch (IOException | InvalidPathException ex) {
            LogUtils.getLogger().error("YLMCL capture unavailable; continuing server startup", ex);
        }
        session = resolved;
        if (session != null) MinecraftForge.EVENT_BUS.register(this);
    }

    @SubscribeEvent
    public void afterTick(TickEvent.ServerTickEvent tick) {
        if (disabled || tick.phase != TickEvent.Phase.END || ++ticks % 10 != 0) return;
        Path request = session.resolve("request");
        if (!Files.exists(request, LinkOption.NOFOLLOW_LINKS)) return;
        try {
            if (!Files.isRegularFile(request, LinkOption.NOFOLLOW_LINKS) || Files.size(request) != 32)
                throw new IOException("Invalid capture request");
            String id = Files.readString(request);
            if (!id.matches("[0-9a-f]{32}")) throw new IOException("Invalid capture ID");
            Path job = Files.createDirectory(session.resolve(id));
            Files.move(request, job.resolve("claimed"), StandardCopyOption.ATOMIC_MOVE);
            try {
                long age = System.currentTimeMillis() - Files.getLastModifiedTime(job.resolve("claimed")).toMillis();
                if (age < -1000 || age > 15000) throw new IOException("Expired capture request");
                MinecraftServer server = tick.getServer();
                // MinecraftServer.getWorldPath(LevelResource.ROOT)
                Path world = server.m_129843_(LevelResource.f_78182_).toAbsolutePath().normalize();
                long start = System.nanoTime();
                if (session.startsWith(world.getParent()) || world.startsWith(session))
                    throw new IOException("Capture session must be outside the server");
                // MinecraftServer.saveEverything(suppressLog, flush, force), including PlayerList.
                if (!server.m_195514_(true, true, true)) throw new IOException("World save failed");
                Files.writeString(job.resolve("origin"), world.toString(), StandardOpenOption.CREATE_NEW);
                Files.writeString(job.resolve("captured-ms"), Long.toString(System.currentTimeMillis()),
                    StandardOpenOption.CREATE_NEW);
                FrozenWorld.publish(world, job, start + TimeUnit.SECONDS.toNanos(5));
                LogUtils.getLogger().info("YLMCL capture {} ready; save + copy {} ms", id,
                    TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - start));
            } catch (Exception ex) {
                Files.writeString(job.resolve("failed"), ex.toString(), StandardOpenOption.CREATE_NEW);
                LogUtils.getLogger().warn("YLMCL capture failed", ex);
                // No readers consume 'building'. Release partial copies off the tick thread.
                java.util.concurrent.CompletableFuture.runAsync(() -> {
                    try { FrozenWorld.discardPartial(job.resolve("building")); }
                    catch (IOException failure) { LogUtils.getLogger().warn("Partial view retained", failure); }
                });
            }
        } catch (Exception ex) {
            // Do not repeatedly stall ticks on a malformed or inaccessible session.
            disabled = true;
            LogUtils.getLogger().error("YLMCL capture session disabled", ex);
        }
    }
}
