package org.ylmcl.capture;

import java.lang.instrument.Instrumentation;
import java.lang.reflect.*;
import java.nio.file.Path;
import java.util.*;
import java.util.concurrent.Executor;

/** Semantic operations, not version tests. Never select an arbitrary method by its descriptor. */
final class Bindings {
  final Object server;
  final Executor executor;
  final String platform;
  final Class<?> core, bukkit;
  private final Method thread, worldPath, flush, playerList, savePlayers;
  private final Object rootKey;

  static Bindings discover(Instrumentation instrumentation) throws ReflectiveOperationException {
    Map<String, Class<?>> available = new HashMap<>();
    for (Class<?> type : instrumentation.getAllLoadedClasses()) {
      String n = type.getName();
      if (n.equals("net.minecraft.server.MinecraftServer")
          || n.equals("net.fabricmc.loader.api.FabricLoader")
          || n.equals("org.bukkit.Bukkit")
          || n.endsWith(".ServerLifecycleHooks")) available.put(n, type);
    }
    Class<?> core = available.get("net.minecraft.server.MinecraftServer");
    if (core == null) return null;
    if (!Executor.class.isAssignableFrom(core))
      throw new UnsupportedOperationException("旧式服务端没有可核实的全局保存任务队列，请正常停服后取点");
    Class<?> bukkit = available.get("org.bukkit.Bukkit");
    Object wrapper = bukkit == null ? null : bukkit.getMethod("getServer").invoke(null);
    if (wrapper != null) {
      try {
        Class.forName(
            "io.papermc.paper.threadedregions.RegionizedServer", false, core.getClassLoader());
        throw new UnsupportedOperationException("分区线程服务端没有单一的世界保存边界");
      } catch (ClassNotFoundException ordinaryPaper) {
        /* global server executor */
      }
      Object srv = wrapper.getClass().getMethod("getServer").invoke(wrapper);
      return new Bindings(core, srv, "Bukkit / Paper", bukkit);
    }
    // A Forge modpack can expose a Fabric Loader API shim. Prefer a real server
    // from native lifecycle hooks; presence of either API alone proves nothing.
    String[] providers = {
      "net.neoforged.neoforge.server.ServerLifecycleHooks",
      "net.minecraftforge.server.ServerLifecycleHooks",
      "net.minecraftforge.fml.server.ServerLifecycleHooks"
    };
    for (String provider : providers) {
      Class<?> hooks = available.get(provider);
      if (hooks != null) {
        Object srv = optionalInstance(hooks, "getCurrentServer", null);
        if (core.isInstance(srv))
          return new Bindings(
              core, srv, provider.contains("neoforged") ? "NeoForge" : "Forge", null);
      }
    }
    Class<?> fabric = available.get("net.fabricmc.loader.api.FabricLoader");
    if (fabric != null) {
      Object loader = optionalInstance(fabric, "getInstance", null);
      Object srv = loader == null ? null : optionalInstance(fabric, "getGameInstance", loader);
      if (core.isInstance(srv)) return new Bindings(core, srv, "Fabric", null);
    }
    return null;
  }

  private static Object optionalInstance(Class<?> provider, String method, Object receiver)
      throws ReflectiveOperationException {
    try {
      return provider.getMethod(method).invoke(receiver);
    } catch (NoSuchMethodException missing) {
      return null;
    } catch (InvocationTargetException failure) {
      if (failure.getCause() instanceof UnsupportedOperationException) return null;
      throw failure;
    }
  }

  private Bindings(Class<?> core, Object srv, String platform, Class<?> bukkit)
      throws ReflectiveOperationException {
    if (!core.isInstance(srv) || !(srv instanceof Executor))
      throw new UnsupportedOperationException("没有可验证的服务端执行队列");
    this.core = core;
    server = srv;
    executor = (Executor) srv;
    this.platform = platform;
    this.bukkit = bukkit;
    thread =
        find(
            core,
            new String[] {"getRunningThread", "getThread", "method_3777", "m_6304_"},
            new Class<?>[0],
            Thread.class);
    Class<?> pathKey = null;
    Method accessor = null;
    for (String name : new String[] {"getWorldPath", "getSavePath", "method_27050", "m_129843_"}) {
      for (Method m : core.getMethods())
        if (m.getName().equals(name)
            && m.getParameterCount() == 1
            && m.getReturnType() == Path.class) {
          if (accessor != null) throw new NoSuchMethodException("ambiguous world root accessor");
          accessor = m;
          pathKey = m.getParameterTypes()[0];
        }
    }
    if (pathKey == null) throw new NoSuchMethodException("world root accessor");
    worldPath = accessor;
    Object key = null;
    for (String name : new String[] {"ROOT", "field_24188", "f_78182_"}) {
      try {
        Field f = pathKey.getField(name);
        if (f.getType() == pathKey && Modifier.isStatic(f.getModifiers())) key = f.get(null);
      } catch (NoSuchFieldException ignored) {
      }
    }
    if (key == null) throw new NoSuchFieldException("world root resource");
    rootKey = key;
    Class<?>[] flags = {boolean.class, boolean.class, boolean.class};
    Method all;
    try {
      all =
          find(
              core,
              new String[] {"saveEverything", "saveAll", "method_39218", "m_195514_"},
              flags,
              boolean.class);
    } catch (NoSuchMethodException older) {
      all = null;
    }
    if (all != null) {
      flush = all;
      playerList = null;
      savePlayers = null;
    } else {
      // Older servers expose the two halves of the save-all command separately.
      flush =
          find(
              core,
              new String[] {"saveAllChunks", "save", "method_3723", "m_129885_"},
              flags,
              boolean.class);
      playerList =
          find(
              core,
              new String[] {"getPlayerList", "getPlayerManager", "method_3760", "m_6846_"},
              new Class<?>[0],
              null);
      savePlayers =
          find(
              playerList.getReturnType(),
              new String[] {"saveAll", "saveAllPlayerData", "method_14617", "m_11287_"},
              new Class<?>[0],
              void.class);
    }
  }

  static Method find(Class<?> owner, String[] names, Class<?>[] args, Class<?> returns)
      throws NoSuchMethodException {
    for (String name : names)
      try {
        Method m = owner.getMethod(name, args);
        if (!Modifier.isStatic(m.getModifiers())
            && (returns == null || m.getReturnType() == returns)) return m;
      } catch (NoSuchMethodException ignored) {
      }
    throw new NoSuchMethodException(owner.getName() + "." + Arrays.toString(names));
  }

  static Method findStatic(Class<?> owner, String[] names, Class<?>[] args)
      throws NoSuchMethodException {
    for (String name : names)
      try {
        Method m = owner.getMethod(name, args);
        if (Modifier.isStatic(m.getModifiers()) && m.getReturnType() == void.class) return m;
      } catch (NoSuchMethodException ignored) {
      }
    throw new NoSuchMethodException(owner.getName() + "." + Arrays.toString(names));
  }

  boolean betweenTicks() throws ReflectiveOperationException {
    if (thread.invoke(server) != Thread.currentThread()) return false;
    // Only accept the top-level server idle/task pump, never a nested chunk load or save.
    StackTraceElement child = null;
    Set<StackTraceElement> frames = new HashSet<>();
    for (StackTraceElement frame : Thread.currentThread().getStackTrace()) {
      String n = frame.getMethodName();
      // Reject re-entrant work pumps inside an in-progress save/tick.
      if (!frames.add(frame)) return false;
      if (n.equals("tickServer")
          || n.equals("method_3748")
          || n.equals("m_5705_")
          || n.equals(flush.getName())) return false;
      if (core.getName().equals(frame.getClassName())
          && (n.equals("runServer") || n.equals("method_29741") || n.equals("m_130011_"))) {
        if (child == null) return false;
        for (Class<?> c = server.getClass(); c != null; c = c.getSuperclass()) {
          if (!c.getName().equals(child.getClassName())) continue;
          String pump = child.getMethodName();
          return pump.equals("waitUntilNextTick")
              || pump.equals("runTasksTillTickEnd")
              || pump.equals("method_16208")
              || pump.equals("m_130012_")
              || pump.equals("runAllTasks")
              || pump.equals("runTasks")
              || pump.equals("method_5383")
              || pump.equals("recordTaskExecutionTimeWhileWaiting");
        }
        return false;
      }
      child = frame;
    }
    return false;
  }

  Set<Object> levels() throws ReflectiveOperationException, java.io.IOException {
    Method all = find(core, new String[]{"getAllLevels", "method_3738", "m_129785_"}, new Class<?>[0], Iterable.class);
    Set<Object> levels = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());
    for (Object level : (Iterable<?>) all.invoke(server))
      if (level == null || !levels.add(level)) throw new java.io.IOException("Invalid loaded dimension");
    if (levels.isEmpty()) throw new java.io.IOException("No loaded dimensions");
    if (bukkit != null) {
      Set<Object> active = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());
      for (Object w : (List<?>) bukkit.getMethod("getWorlds").invoke(null))
        active.add(w.getClass().getMethod("getHandle").invoke(w));
      if (!levels.equals(active)) throw new java.io.IOException("Bukkit and engine worlds disagree");
    }
    return levels;
  }

  List<Path> worlds() throws ReflectiveOperationException, java.io.IOException {
    Path primary = ((Path) worldPath.invoke(server, rootKey)).toAbsolutePath().normalize();
    if (!primary.equals(primary.toRealPath()))
      throw new java.io.IOException("Redirected primary world");
    LinkedHashSet<Path> roots = new LinkedHashSet<>();
    roots.add(primary);
    if (bukkit != null) {
      Class<?> world = Class.forName("org.bukkit.World", false, bukkit.getClassLoader());
      Method folder = world.getMethod("getWorldFolder");
      for (Object w : (List<?>) bukkit.getMethod("getWorlds").invoke(null)) {
        Path path = ((java.io.File) folder.invoke(w)).toPath().toAbsolutePath().normalize();
        if (!path.equals(path.toRealPath()))
          throw new java.io.IOException("Redirected Bukkit world");
        if (!path.startsWith(primary)) {
          if (!path.getParent().equals(primary.getParent()))
            throw new java.io.IOException("World outside server root");
          roots.add(path);
        }
      }
    }
    return new ArrayList<>(roots);
  }

  void save() throws ReflectiveOperationException, java.io.IOException {
    if (playerList != null) savePlayers.invoke(playerList.invoke(server));
    if (!Boolean.TRUE.equals(flush.invoke(server, true, true, true)))
      throw new java.io.IOException("Game did not confirm save");
  }
}
