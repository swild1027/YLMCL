package org.ylmcl.capture;

import java.io.*;
import java.lang.instrument.Instrumentation;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;

// Only storage labels cross the mailbox, never credentials or connection settings.
final class AssetCapture {
  private static final String COB = "com.cobblemon.mod.common.", STORE = COB + "api.storage.";
  final Path world;
  Path ledger;
  private String pokemonMode = "none", economyMode = "none";
  private Object factory, adapter, registries;
  private Method serialize, getFile, compressed;
  private Object gson;

  private AssetCapture(Path world) {
    this.world = world;
  }

  static List<Class<?>> providers(Instrumentation instrumentation) {
    List<Class<?>> result = new ArrayList<>();
    for (Class<?> c : instrumentation.getAllLoadedClasses()) {
      if (c.getName().equals(COB + "Cobblemon")
          || c.getName().equals("org.krripe.beconomy.config.ConfigManager")) result.add(c);
    }
    return result;
  }

  static AssetCapture discover(List<Class<?>> providers, Object server, Path world) throws IOException {
    AssetCapture a = new AssetCapture(world);
    for (Class<?> c : providers) {
      if (c.getName().equals(COB + "Cobblemon")) {
        try {
          a.pokemon(c, server);
        } catch (ReflectiveOperationException | RuntimeException | LinkageError ex) {
          a.factory = null;
          a.pokemonMode = "unknown";
        }
      } else if (c.getName().equals("org.krripe.beconomy.config.ConfigManager")) {
        try {
          a.economy(c);
          if (a.ledger != null) SaveTrace.require(c, "balance");
        } catch (ReflectiveOperationException | RuntimeException | LinkageError ex) {
          a.ledger = null;
          a.economyMode = "unknown";
        }
      }
    }
    if (a.pokemonMode.equals("unknown") || a.economyMode.equals("unknown"))
      throw new IOException("无法核实已加载资产的保存后端，请停服核实");
    return a;
  }

  private static Object call(Object o, String m) throws ReflectiveOperationException {
    return o.getClass().getMethod(m).invoke(o);
  }

  private static Object field(Class<?> c, Object o, String name)
      throws ReflectiveOperationException {
    Field f = c.getDeclaredField(name);
    f.setAccessible(true);
    return f.get(o);
  }

  private void economy(Class<?> c) throws ReflectiveOperationException {
    Object cfg = call(c.getField("INSTANCE").get(null), "getConfig");
    boolean local = Boolean.TRUE.equals(call(cfg, "getLocalSave")),
        db = Boolean.TRUE.equals(call(cfg, "getDatabaseSave"));
    if (local && !db) {
      ledger = Paths.get("config", "beconomy", "user").toAbsolutePath().normalize();
      economyMode = "localJson";
    } else if (db && !local) {
      String backend =
          String.valueOf(call(call(cfg, "getDatabase"), "getType")).toLowerCase(Locale.ROOT);
      economyMode =
          Arrays.asList("mysql", "postgresql", "sqlite", "mongodb").contains(backend)
              ? backend
              : "unknown";
    } else economyMode = "unknown";
  }

  private void pokemon(Class<?> c, Object server) throws ReflectiveOperationException {
    Object storage = call(c.getField("INSTANCE").get(null), "getStorage");
    pokemonMode = "unknown";
    if (!storage.getClass().getName().equals(STORE + "PokemonStoreManager")) return;
    Iterator<?> it = ((Iterable<?>) field(storage.getClass(), storage, "factories")).iterator();
    if (!it.hasNext()) return;
    Object f = it.next();
    if (it.hasNext()
        || !f.getClass().getName().equals(STORE + "factory.FileBackedPokemonStoreFactory")) return;
    Object a = field(f.getClass(), f, "adapter");
    String type = a.getClass().getName();
    if (type.equals(STORE + "adapter.database.MongoDBStoreAdapter")) {
      pokemonMode = "mongodb";
      return;
    }
    boolean nbt = type.equals(STORE + "adapter.flatfile.NBTStoreAdapter");
    if (!nbt && !type.equals(STORE + "adapter.flatfile.JSONStoreAdapter")) return;
    Class<?> parent = a.getClass().getSuperclass();
    if (!parent.getName().equals(STORE + "adapter.flatfile.OneToOneFileStoreAdapter")) return;
    Path base = Paths.get((String) field(parent, a, "rootFolder")).toAbsolutePath().normalize();
    if (!base.equals(world.resolve("pokemon"))) return;
    Class<?> iface =
        Class.forName(STORE + "adapter.flatfile.FileStoreAdapter", false, c.getClassLoader());
    for (Method m : iface.getMethods())
      if (m.getName().equals("serialize") && m.getParameterCount() == 2) serialize = m;
    if (serialize == null) return;
    for (String name :
        new String[] {"registryAccess", "getRegistryManager", "method_30611", "m_206579_"}) {
      try {
        Method m = server.getClass().getMethod(name);
        if (serialize.getParameterTypes()[1].isAssignableFrom(m.getReturnType())) {
          registries = m.invoke(server);
          break;
        }
      } catch (NoSuchMethodException ignored) {
      }
    }
    if (registries == null) return;
    getFile = parent.getMethod("getFile", Class.class, UUID.class);
    if (nbt) {
      Class<?> io;
      try {
        io = Class.forName("net.minecraft.class_2507", false, c.getClassLoader());
      } catch (ClassNotFoundException named) {
        io = Class.forName("net.minecraft.nbt.NbtIo", false, c.getClassLoader());
      }
      for (Method m : io.getMethods())
        if (Arrays.asList("method_10634","writeCompressed","m_128947_").contains(m.getName())
            && m.getParameterCount() == 2 && m.getParameterTypes()[1] == OutputStream.class)
          compressed = m;
      if (compressed == null) return;
    } else gson = field(a.getClass(), a, "gson");
    adapter = a;
    factory = f;
    pokemonMode = nbt ? "nbt" : "json";
  }

  String receipt() {
    return "{\"cobblemon\":\"" + pokemonMode + "\",\"beconomy\":\"" + economyMode + "\"}";
  }

  void drain(long deadline) throws Exception {
    if (factory != null) {
      ExecutorService writer = (ExecutorService) field(factory.getClass(), factory, "saveExecutor");
      if (!singleWriter(writer))
        throw new IOException("未确认 Cobblemon 单写队列");
      writer.submit(() -> {}).get(Math.max(1, deadline - System.nanoTime()), TimeUnit.NANOSECONDS);
    }
  }

  static boolean singleWriter(ExecutorService writer) {
    String name = writer.getClass().getName();
    return name.equals("java.util.concurrent.Executors$FinalizableDelegatedExecutorService")
        || name.equals("java.util.concurrent.Executors$AutoShutdownDelegatedExecutorService");
  }

  Set<Path> writeCachedStores(Path copy, long deadline) throws Exception {
    Set<Path> changed = new HashSet<>();
    if (factory == null) return changed;
    // Cover pending changes without clearing live dirty flags: use the real serializer
    // and write into the unpublished view instead of overwriting live player files.
    Map<?, ?> stores = (Map<?, ?>) field(factory.getClass(), factory, "storeCaches");
    for (Map.Entry<?, ?> type : stores.entrySet()) {
      Map<?, ?> cache = (Map<?, ?>) call(type.getValue(), "getCacheMap");
      for (Map.Entry<?, ?> item : cache.entrySet()) {
        if (System.nanoTime() - deadline >= 0)
          throw new IOException("Cobblemon capture pause budget exceeded");
        Path src =
            ((File) getFile.invoke(adapter, type.getKey(), item.getKey()))
                .toPath()
                .toAbsolutePath()
                .normalize();
        if (!src.startsWith(world.resolve("pokemon")))
          throw new IOException("Unexpected Pokemon store path");
        Path target = copy.resolve(world.relativize(src));
        if (!changed.add(target)) throw new IOException("Repeated Pokemon store");
        Files.createDirectories(target.getParent());
        Object serialized = serialize.invoke(adapter, item.getValue(), registries);
        // Use the same serializer/codec, not the adapter's live path writer.
        // PrintWriter can silently lose errors. Check the exact staged bytes.
        byte[] encoded;
        if (compressed != null) {
          ByteArrayOutputStream bytes = new ByteArrayOutputStream();
          compressed.invoke(null, serialized, bytes);
          encoded = bytes.toByteArray();
        } else {
          Class<?> element = Class.forName("com.google.gson.JsonElement", false, gson.getClass().getClassLoader());
          String text = (String) gson.getClass().getMethod("toJson", element).invoke(gson, serialized);
          encoded = text.getBytes(java.nio.charset.StandardCharsets.UTF_8);
        }
        Files.write(target, encoded, StandardOpenOption.CREATE, StandardOpenOption.TRUNCATE_EXISTING,
            StandardOpenOption.WRITE, LinkOption.NOFOLLOW_LINKS);
        if (encoded.length == 0 || !Arrays.equals(encoded, Files.readAllBytes(target)))
          throw new IOException("Cobblemon did not publish the cached store");
      }
    }
    return changed;
  }
}
