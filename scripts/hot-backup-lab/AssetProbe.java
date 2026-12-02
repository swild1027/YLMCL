package org.ylmcl.capture;

import java.lang.instrument.Instrumentation;
import java.lang.reflect.Method;
import java.math.BigDecimal;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.FutureTask;

/** QA-only trainer, no renderer, account or commands on a production instance. */
public final class AssetProbe {
  private static final UUID TRAINER = UUID.fromString("53379aa1-326b-49c6-b0b4-aa0300000001");

  public static void premain(String arg, Instrumentation i) {
    Thread t =
        new Thread(
            () -> {
              try {
                Path dir = Paths.get(arg);
                Bindings b = null;
                while (b == null) {
                  Thread.sleep(500);
                  b = Bindings.discover(i);
                }
                final Bindings game = b;
                for (; ; ) {
                  Thread.sleep(100);
                  Path request = dir.resolve("op");
                  if (!Files.exists(request)) continue;
                  String op = new String(Files.readAllBytes(request), "UTF-8");
                  Files.delete(request);
                  FutureTask<String> task = new FutureTask<>(() -> run(game.server, op));
                  game.executor.execute(task);
                  String reply;
                  try {
                    reply = task.get();
                  } catch (Exception e) {
                    e.printStackTrace();
                    reply = "error";
                  }
                  Path tmp = dir.resolve("tmp");
                  Files.write(tmp, reply.getBytes("UTF-8"));
                  Files.move(tmp, dir.resolve("reply"), StandardCopyOption.ATOMIC_MOVE);
                }
              } catch (Throwable e) {
                e.printStackTrace();
              }
            });
    t.setDaemon(true);
    t.start();
  }

  private static String run(Object server, String op) throws Exception {
    ClassLoader cl = server.getClass().getClassLoader();
    Class<?> c = cl.loadClass("com.cobblemon.mod.common.Cobblemon"),
        p = cl.loadClass("com.cobblemon.mod.common.pokemon.Pokemon");
    Object store = c.getMethod("getStorage").invoke(c.getField("INSTANCE").get(null));
    Method partyGetter =
        Arrays.stream(store.getClass().getMethods())
            .filter(
                m ->
                    m.getName().equals("getParty")
                        && m.getParameterCount() == 2
                        && m.getParameterTypes()[0] == UUID.class)
            .findFirst()
            .get();
    Object reg = server.getClass().getMethod("method_30611").invoke(server);
    Object party = partyGetter.invoke(store, TRAINER, reg),
        pc =
            store
                .getClass()
                .getMethod("getPC", partyGetter.getParameterTypes())
                .invoke(store, TRAINER, reg);
    Class<?> e = cl.loadClass("org.krripe.beconomy.config.ConfigManager");
    Object economy = e.getField("INSTANCE").get(null);
    if (op.equals("seed")) {
      Class<?> species = cl.loadClass("com.cobblemon.mod.common.api.pokemon.PokemonSpecies");
      Object pikachu = species.getMethod("getByName", String.class).invoke(null, "pikachu");
      if (!Boolean.TRUE.equals(
          party
              .getClass()
              .getMethod("add", p)
              .invoke(
                  party, pikachu.getClass().getMethod("create", int.class).invoke(pikachu, 10))))
        throw new IllegalStateException();
    } else if (op.equals("move")) {
      Object pokemon = ((Iterable<?>) party).iterator().next();
      if (!Boolean.TRUE.equals(party.getClass().getMethod("remove", p).invoke(party, pokemon))
          || !Boolean.TRUE.equals(pc.getClass().getMethod("add", p).invoke(pc, pokemon)))
        throw new IllegalStateException();
    } else if (!op.equals("read")) throw new IllegalArgumentException();
    if (!op.equals("read"))
      e.getMethod("setBalance", UUID.class, BigDecimal.class, String.class)
          .invoke(economy, TRAINER, new BigDecimal(op.equals("seed") ? "10" : "55"), "GoldCoins");
    return ids(party)
        + "|"
        + ids(pc)
        + "|"
        + e.getMethod("getBalance", UUID.class, String.class).invoke(economy, TRAINER, "GoldCoins");
  }

  private static List<String> ids(Object store) throws Exception {
    List<String> out = new ArrayList<>();
    for (Object mon : (Iterable<?>) store)
      out.add(mon.getClass().getMethod("getUuid").invoke(mon).toString());
    return out;
  }
}
