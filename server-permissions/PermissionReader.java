package org.ylmcl.permissions;

import com.google.gson.Gson;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import net.luckperms.api.LuckPerms;
import net.luckperms.api.LuckPermsProvider;
import net.luckperms.api.context.MutableContextSet;
import net.luckperms.api.model.user.User;
import net.luckperms.api.node.Node;
import net.luckperms.api.node.metadata.types.InheritanceOriginMetadata;
import net.luckperms.api.query.QueryOptions;
import org.bukkit.World;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.plugin.java.JavaPlugin;

public final class PermissionReader extends JavaPlugin {
    private static final Gson JSON = new Gson();

    @Override
    public boolean onCommand(CommandSender sender, Command command, String label, String[] args) {
        if (sender != getServer().getConsoleSender() || args.length != 4
                || !args[0].matches("[0-9a-f]{16,64}") || !args[1].matches("[A-Za-z0-9_-]{1,36}")
                || !args[2].matches("(?:[0-9a-f]{2}){1,240}") || !args[3].matches("[a-zA-Z0-9_.*:-]{1,160}")) {
            return true;
        }
        String player = args[1];
        String worldName = new String(HexFormat.of().parseHex(args[2]), StandardCharsets.UTF_8);
        String permission = args[3];
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("nonce", args[0]);
        result.put("player", player);
        result.put("world", worldName);
        result.put("permission", permission);
        result.put("adapter", getDescription().getVersion());
        result.put("pluginVersion", getServer().getPluginManager().getPlugin("LuckPerms").getDescription().getVersion());
        World world = getServer().getWorld(worldName);
        if (world == null) {
            reply(result, "world_unavailable");
            return true;
        }
        result.put("worldId", world.getUID().toString());
        LuckPerms api = LuckPermsProvider.get();
        Player online;
        CompletableFuture<UUID> identity;
        if (player.length() == 36) {
            UUID id;
            try { id = UUID.fromString(player); }
            catch (IllegalArgumentException e) { reply(result, "identity_unknown"); return true; }
            online = getServer().getPlayer(id);
            identity = CompletableFuture.completedFuture(id);
        } else {
            online = getServer().getPlayerExact(player);
            identity = online == null ? api.getUserManager().lookupUniqueId(player)
                    : CompletableFuture.completedFuture(online.getUniqueId());
        }
        // All Bukkit observations belong to this server tick. Storage lookup can finish off-thread.
        boolean live = online != null && online.getWorld().getUID().equals(world.getUID());
        result.put("mode", live ? "current" : online == null ? "offline_world" : "other_world");
        QueryOptions options = live ? api.getContextManager().getQueryOptions(online)
                : api.getContextManager().getStaticQueryOptions();
        if (!live) {
            MutableContextSet context = options.context().mutableCopy();
            context.removeAll("world");
            context.add("world", world.getName());
            options = options.toBuilder().context(context).build();
        }
        final QueryOptions query = options;
        result.put("contextAt", System.currentTimeMillis() / 1000);
        result.put("identitySource", online != null ? "online" : player.length() == 36 ? "supplied_uuid" : "stored_name");
        result.put("context", query.context().toMap());
        identity.thenCompose(id -> id == null ? CompletableFuture.<User>completedFuture(null)
                : api.getUserManager().loadUser(id)).thenAccept(user -> {
            if (user == null) { reply(result, "identity_unknown"); return; }
            try {
                result.put("uuid", user.getUniqueId().toString());
                var answer = user.getCachedData().getPermissionData(query).queryPermission(permission);
                result.put("decision", answer.result().name().toLowerCase(java.util.Locale.ROOT));
                Node node = answer.node();
                if (node != null) {
                    result.put("rule", node.getKey());
                    result.put("ruleContext", node.getContexts().toMap());
                    node.getMetadata(InheritanceOriginMetadata.KEY).ifPresent(origin -> {
                        result.put("holderType", origin.getOrigin().getType());
                        result.put("holder", origin.getOrigin().getName());
                    });
                }
                reply(result, null);
            } finally {
                if (online == null) api.getUserManager().cleanupUser(user);
            }
        }).exceptionally(error -> { reply(result, "query_failed"); return null; });
        return true;
    }

    private void reply(Map<String, Object> result, String reason) {
        if (reason != null) result.put("reason", reason);
        result.put("observedAt", System.currentTimeMillis() / 1000);
        getLogger().info("YLMCL_PERMISSION " + JSON.toJson(result));
    }
}
