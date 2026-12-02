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
  private Method serialize, getFile, write;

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

  static AssetCapture discover(List<Class<?>> providers, Object server, Path world) {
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
        } catch (ReflectiveOperationException | RuntimeException | LinkageError ex) {
          a.ledger = null;
          a.economyMode = "unknown";
        }
      }
    }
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
    write = parent.getMethod("save", File.class, Object.class);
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
      writer.submit(() -> {}).get(Math.max(1, deadline - System.nanoTime()), TimeUnit.NANOSECONDS);
    }
  }

  void writeCachedStores(Path copy, long deadline) throws Exception {
    if (factory == null) return;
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
        Files.createDirectories(target.getParent());
        write.invoke(
            adapter, target.toFile(), serialize.invoke(adapter, item.getValue(), registries));
      }
    }
  }
}
