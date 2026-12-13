package org.ylmcl.capture;

import java.io.*;
import java.lang.reflect.*;
import java.nio.file.*;
import java.security.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.zip.GZIPInputStream;

/** A save result is not a commit. Bind the actual write set to a single frozen cut. */
final class SaveProof {
  private final Bindings api;
  private final List<Path> roots;
  private final Set<Object> levels;
  private final Set<Path> required = new HashSet<>();
  private final Map<Path, Object> written = new HashMap<>();
  private final List<ExecutorService> writers = new ArrayList<>();
  private final List<Object> chains = new ArrayList<>();
  private final List<Object> regionQueues = new ArrayList<>();
  private final Set<Object> late = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());
  private final Class<?> nbt;
  private final Class<?> neo;
  private long revision;
  private List<RegionProof> regions;

  SaveProof(Bindings api, List<Path> roots) throws Exception {
    this.api = api;
    this.roots = roots;
    levels = api.levels();
    ClassLoader loader = api.core.getClassLoader();
    boolean fabric = api.platform.equals("Fabric") && levels.iterator().next().getClass().getName().equals("net.minecraft.class_3218");
    nbt = Class.forName(fabric ? "net.minecraft.class_2507" : "net.minecraft.nbt.NbtIo", false, loader);
    SaveTrace.require(nbt, "nbt");
    SaveTrace.require(Class.forName(fabric ? "net.minecraft.class_2861" :
        "net.minecraft.world.level.chunk.storage.RegionFile", false, loader), "region");
    SaveTrace.require(levels.iterator().next().getClass(), "level");
    // Modern SavedDataStorage owns the future itself; the earlier NeoForge
    // backport chains its own IOUtilities writes instead.
    neo = api.platform.equals("NeoForge") && !hasGlobalStorage() ?
        Class.forName("net.neoforged.neoforge.common.IOUtilities", false, loader) : null;
    if (neo != null) SaveTrace.require(neo, "neo");
    for (Path root : roots) required.add(root.resolve("level.dat"));
    inventory(null);
  }

  private boolean hasGlobalStorage() {
    try {
      return api.core.getMethod("getDataStorage").getReturnType().getName()
          .equals("net.minecraft.world.level.storage.SavedDataStorage");
    } catch (NoSuchMethodException missing) {
      return false;
    }
  }

  private static Object call(Object obj, String... names) throws ReflectiveOperationException {
    Class<?> owner = obj.getClass();
    while (!Modifier.isPublic(owner.getModifiers())) owner = owner.getSuperclass();
    return Bindings.find(owner, names, new Class<?>[0], null).invoke(obj);
  }

  private static Object field(Object obj, String... names) throws ReflectiveOperationException {
    for (String name : names) {
      try {
        Field f = obj.getClass().getDeclaredField(name);
        f.setAccessible(true);
        return f.get(obj);
      } catch (NoSuchFieldException missing) {
        // Try the next known mapping.
      }
    }
    throw new NoSuchFieldException(obj.getClass().getName() + "." + names[0]);
  }

  Path rootOf(Path file) throws IOException {
    for (Path root : roots) if (file.startsWith(root)) return root;
    throw new IOException("活动维度或保存目标在本次世界范围之外");
  }

  private void inventory(SaveTrace trace) throws Exception {
    boolean after = trace != null;
    Set<Path> folders = new HashSet<>();
    List<Object> owners = new ArrayList<>(levels);
    if (hasGlobalStorage()) owners.add(api.server);
    for (Object level : owners) {
      Object store = call(level, "getDataStorage", "method_17983", "m_8895_");
      Object dir = field(store, "dataFolder", "field_17664", "f_78146_");
      Path data = (dir instanceof File ? ((File)dir).toPath() : (Path)dir).toAbsolutePath().normalize();
      rootOf(data);
      if (!folders.add(data) || (!Files.notExists(data, LinkOption.NOFOLLOW_LINKS) && !data.equals(data.toRealPath())))
        throw new IOException("重叠或重定向的维度存储");
      if (!after && dir instanceof Path) {
        if (!(field(store, "pendingWriteFuture") instanceof CompletableFuture))
          throw new IOException("未确认维度异步保存队列");
        chains.add(store);
        if (api.bukkit != null && level != api.server) {
          ClassLoader loader = api.core.getClassLoader();
          String owner = "ca.spottedleaf.moonrise.patches.chunk_system.io.MoonriseRegionFileIO";
          Class<?> io = Class.forName(owner, false, loader);
          Class<?> type = Class.forName(owner + "$RegionFileType", false, loader);
          Method lookup = io.getMethod("getControllerFor",
              Class.forName("net.minecraft.server.level.ServerLevel", false, loader), type);
          for (Object t : type.getEnumConstants()) regionQueues.add(lookup.invoke(null, level, t));
        }
      } else if (!after && api.bukkit != null) {
        ExecutorService writer = (ExecutorService) field(store, "ioExecutor");
        if (!AssetCapture.singleWriter(writer))
          throw new IOException("未确认 Paper 单写队列");
        writers.add(writer);
      }
      Map<?, ?> cache = (Map<?, ?>) field(store, "cache", "field_134", "f_78144_");
      for (Map.Entry<?, ?> e : cache.entrySet()) {
        Object state = e.getValue();
        if (state instanceof Optional) state = ((Optional<?>) state).orElse(null);
        if (state == null || !Boolean.TRUE.equals(call(state, "isDirty", "method_79", "m_77764_"))) continue;
        // Capabilities, attachments and some mods override isDirty() to
        // always return true. Require the actual save's clear, no subsequent
        // re-dirty, AND a matching write/readback, not a mod allowlist.
        if (after && !trace.cleared.contains(state)) late.add(store);
        Object key = e.getKey();
        Path file;
        if (key instanceof String) file = data.resolve(key + ".dat").normalize();
        else {
          Object id = call(key, "id");
          Method path = store.getClass().getDeclaredMethod("getDataFile", id.getClass());
          path.setAccessible(true);
          file = ((Path) path.invoke(store, id)).toAbsolutePath().normalize();
        }
        if (!file.startsWith(data)) throw new IOException("Invalid saved data path");
        required.add(file);
      }
    }
    Object list = call(api.server, "getPlayerList", "method_3760", "m_6846_");
    for (Object player : (List<?>) call(list, "getPlayers", "method_14571", "m_11314_")) {
      UUID id = (UUID) call(player, "getUUID", "method_5667", "m_20148_");
      required.add(roots.get(0).resolve("playerdata").resolve(id + ".dat"));
    }
  }

  private void drain(long deadline) throws Exception {
    for (Object store : chains) {
      Object tail = field(store, "pendingWriteFuture");
      ((CompletableFuture<?>)tail).get(remaining(deadline), TimeUnit.NANOSECONDS);
      if (tail != field(store, "pendingWriteFuture")) throw new IOException("维度保存队列仍在变化");
    }
    for (ExecutorService writer : writers)
      writer.submit(() -> {}).get(remaining(deadline), TimeUnit.NANOSECONDS);
    if (neo != null) {
      Field tasks = neo.getDeclaredField("saveDataTasks");
      tasks.setAccessible(true);
      Object tail = tasks.get(null);
      ((CompletableFuture<?>) tail).get(remaining(deadline), TimeUnit.NANOSECONDS);
      if (tail != tasks.get(null)) throw new IOException("NeoForge 保存队列仍在变化");
    }
    for (Object queue : regionQueues) {
      while (Boolean.TRUE.equals(call(queue, "hasTasks"))) {
        remaining(deadline);
        Thread.sleep(1);
      }
    }
    if (api.bukkit != null && regionQueues.isEmpty()) {
      Class<?> io = Class.forName("ca.spottedleaf.moonrise.patches.chunk_system.io.RegionFileIOThread",
          false, api.core.getClassLoader());
      Method scheduled = io.getMethod("getTasksScheduled"), done = io.getMethod("getExecutedTasks");
      while (!Arrays.equals((long[])scheduled.invoke(null), (long[])done.invoke(null))) {
        remaining(deadline);
        Thread.sleep(1);
      }
    }
  }

  private static long remaining(long deadline) throws IOException {
    long left = deadline - System.nanoTime();
    if (left <= 0) throw new IOException("等待保存超过暂停预算");
    return left;
  }

  void save(long deadline) throws Exception {
    remaining(deadline);
    drain(deadline);
    SaveTrace trace = SaveTrace.begin();
    try {
      api.save();
      drain(deadline);
      SaveTrace.boundary();
      inventory(trace);
      // Forge LevelEvent.Save can mark a SavedData dirty *after* the level's
      // data pass. Finish that queue once without firing another world event.
      // Never retry a failed write or clear game-owned flags ourselves.
      if (!late.isEmpty()) {
        for (Object store : late) {
          remaining(deadline);
          if (chains.contains(store)) call(store, "scheduleSave");
          else if (api.bukkit == null) call(store, "save", "method_125", "m_78151_");
          else store.getClass().getMethod("save", boolean.class).invoke(store, true);
        }
        late.clear();
        drain(deadline);
      }
    } finally {
      SaveTrace.end();
    }
    revision = SaveTrace.boundary();
    regions = trace.regions;
    if (!levels.equals(trace.levels)) throw new IOException("未收到所有活动维度的完整保存");
    inventory(trace);
    if (!late.isEmpty()) throw new IOException("保存结束时维度数据仍在变化，请停服取点");
    for (Object[] event : trace.files) {
      Path path = (event[1] instanceof File ? ((File)event[1]).toPath() : (Path)event[1])
          .toAbsolutePath().normalize();
      Path root = rootOf(path);
      String name = path.getFileName().toString();
      if (event[0] instanceof File) {
        // Only an observed successful rename following the matching NBT write
        // can transfer a receipt. Still hash the final file in the frozen copy.
        Path source = ((File) event[0]).toPath().toAbsolutePath().normalize();
        if (!name.endsWith(".dat") || !source.equals(path.resolveSibling(name + ".temp"))
            || !written.containsKey(source) || !Files.notExists(source, LinkOption.NOFOLLOW_LINKS))
          throw new IOException("无法核实维度数据临时文件的提交");
        written.put(path, written.remove(source));
        continue;
      }
      // The game writes a temporary file, then safeReplaceFile can still fail.
      if (root.equals(path.getParent()) && name.matches("level[0-9]+\\.dat"))
        path = root.resolve("level.dat");
      else if (path.getParent().equals(root.resolve("playerdata"))
          && name.matches("[0-9a-f-]{36}-[0-9]+\\.dat"))
        path = path.resolveSibling(name.substring(0, 36) + ".dat");
      written.put(path, event[0]);
    }
    if (!written.keySet().containsAll(required))
      throw new IOException("缺少世界、玩家或待保存数据的写入回执");
    stable();
  }

  void stable() throws Exception {
    if (!levels.equals(api.levels()) || !roots.equals(api.worlds()) || revision != SaveTrace.boundary())
      throw new IOException("固定期间活动维度或保存事务发生变化");
  }

  void verify(Path view, long deadline) throws Exception {
    RegionProof.verify(regions, this, view, deadline);
    byte[] buffer = new byte[65536];
    MessageDigest digest = MessageDigest.getInstance("SHA-256");
    for (Map.Entry<Path, Object> e : written.entrySet()) {
      remaining(deadline);
      Path root = rootOf(e.getKey());
      Path file = view.resolve(root.getFileName()).resolve(root.relativize(e.getKey()));
      Object tag = e.getValue();
      Method write = Bindings.findStatic(nbt, new String[]{"write", "method_10628", "m_128941_"},
          new Class<?>[]{tag.getClass(), DataOutput.class});
      DataOutputStream out = new DataOutputStream(new DigestOutputStream(new OutputStream() {
        public void write(int b) {}
        public void write(byte[] data, int off, int len) {}
      }, digest));
      write.invoke(null, tag, out);
      byte[] expected = digest.digest();
      try (InputStream in = new GZIPInputStream(Files.newInputStream(file, LinkOption.NOFOLLOW_LINKS))) {
        int n;
        while ((n = in.read(buffer)) >= 0) {
          remaining(deadline);
          digest.update(buffer, 0, n);
        }
      }
      if (!Arrays.equals(expected, digest.digest())) throw new IOException("副本与本次游戏保存的 NBT 不符");
    }
    stable();
  }

  int regionCount() { return regions.size(); }

  String receipt(String id) {
    return "save-v2:" + id + ":" + roots.size() + ":" + levels.size() + ":" + written.size();
  }
}
