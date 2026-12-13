package org.ylmcl.capture;

import java.io.IOException;
import java.util.*;

/** Callbacks never acquire a game lock, wait, serialize or invoke a game method. */
public final class SaveTrace {
  private static final Map<ClassLoader, Set<String>> hooks = new WeakHashMap<>();
  private static int pending;
  private static long revision;
  private static String fault;
  private static volatile SaveTrace active;

  final Set<Object> levels = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());
  final List<Object[]> files = new ArrayList<>();
  final List<RegionProof> regions = new ArrayList<>();
  final Set<Object> cleared = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());

  public static void dirty(Object state, boolean dirty) {
    if (active == null && !watching) return;
    synchronized (SaveTrace.class) {
      if (watching && dirty) revision++;
      if (active == null) return;
      if (dirty) active.cleared.remove(state);
      else active.cleared.add(state);
    }
  }

  private static volatile boolean watching;

  static synchronized void release() {
    watching = false;
  }

  static synchronized void register(ClassLoader loader, Set<String> found) {
    hooks.computeIfAbsent(loader, k -> new HashSet<>()).addAll(found);
  }

  static synchronized void require(Class<?> type, String hook) throws IOException {
    if (!hooks.getOrDefault(type.getClassLoader(), Collections.emptySet()).contains(hook))
      throw new IOException("未能观察保存接口 " + hook + "，请停服取点");
  }

  // An exceptional return intentionally leaves an outstanding write. The game
  // may swallow the exception AND clear dirty flags. A later save is not a repair.
  public static synchronized void enter() {
    pending++;
    revision++;
  }

  public static synchronized void leave() {
    pending--;
  }

  public static synchronized void failure(String source) {
    fault = source;
  }

  public static synchronized void intent(Object nbt, Object path) {
    if (active != null) active.files.add(new Object[]{nbt, path});
  }

  public static synchronized boolean renamed(java.io.File source, java.io.File target, boolean ok) {
    if (!ok) fault = "AE2 saved data rename";
    else if (active != null) active.files.add(new Object[]{source, target});
    return ok;
  }

  public static void region(Object file, Object pos, java.nio.ByteBuffer bytes) {
    SaveTrace trace;
    synchronized (SaveTrace.class) { trace = active; }
    if (trace == null) return;
    try {
      RegionProof proof = new RegionProof(file, pos, bytes);
      synchronized (SaveTrace.class) { trace.regions.add(proof); }
    } catch (Exception | LinkageError unsupported) {
      failure("region write observation");
    }
  }

  public static synchronized void saving(Object level, boolean flush, boolean skip) {
    if (active != null && flush && !skip) active.levels.add(level);
  }

  static synchronized long boundary() throws IOException {
    if (fault != null) throw new IOException("游戏存储报告错误，请检查存档并停服核实：" + fault);
    if (pending != 0) throw new IOException("存在未完成或失败的游戏写入，请核实后停服取点");
    return revision;
  }

  static synchronized SaveTrace begin() throws IOException {
    // Region workers can still be completing the previous tick. The forced
    // flush must include those outstanding writes, not start a fresh counter.
    if (fault != null) boundary();
    if (active != null) throw new IOException("Nested capture");
    active = new SaveTrace();
    return active;
  }

  static synchronized void end() {
    active = null;
    watching = true;
  }
}
