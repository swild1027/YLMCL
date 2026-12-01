import java.io.*;
import java.nio.file.*;
import java.lang.reflect.Method;
import org.bukkit.*;
import org.bukkit.block.Chest;
import org.bukkit.command.*;
import org.bukkit.entity.Player;
import org.bukkit.event.*;
import org.bukkit.inventory.*;
import org.bukkit.plugin.EventExecutor;
import org.bukkit.plugin.java.JavaPlugin;

// Test fixture ONLY. The controller supplies a disposable loopback world and offline client.
public final class HotProbe extends JavaPlugin {
    final StringBuilder ticks = new StringBuilder();
    int step;
    boolean active;
    World world;
    Chest chest() { return (Chest)world.getBlockAt(8,160,8).getState(); }
    @Override public void onEnable() {
        world=Bukkit.getWorlds().get(0);
        try {
            Class<? extends Event> type=Class.forName("com.destroystokyo.paper.event.server.ServerTickEndEvent").asSubclass(Event.class);
            Method duration=type.getMethod("getTickDuration");
            getServer().getPluginManager().registerEvent(type,new Listener(){},EventPriority.MONITOR,
                (listener,event)->{try{ticks.append(System.currentTimeMillis()).append(',').append(duration.invoke(event)).append('\n');}catch(Exception e){throw new EventException(e);}},this);
        } catch(Exception e) {throw new IllegalStateException(e);}
        Bukkit.getScheduler().runTaskTimer(this, ()->{
            if(!active)return;
            // Dirty four already-loaded chunks per tick. No artificial sleep on the tick thread.
            for(int i=0;i<4;i++){
                int n=step++ % 1024;
                world.getBlockAt(n%32,161,n/32).setType(((step/1024)%2==0)?Material.STONE:Material.DIRT,false);
            }
        },1,1);
    }
    int count(Inventory inv) {
        int n=0;for(ItemStack item:inv.getContents())if(item!=null&&item.getType()==Material.DIAMOND)n+=item.getAmount();return n;
    }
    @Override public boolean onCommand(CommandSender sender,Command command,String alias,String[] args) {
        if(!(sender instanceof ConsoleCommandSender)||args.length!=1)return false;
        Player p=Bukkit.getPlayerExact("BackupProbe");
        try{
            switch(args[0]){
              case "dump": Files.writeString(Path.of("lab-ticks.csv"),ticks.toString());ticks.setLength(0);break;
              case "arm":
                if(p==null)throw new IllegalStateException("no player");
                p.teleport(new Location(world,8,164,8));p.setGameMode(GameMode.CREATIVE);
                world.getBlockAt(8,160,8).setType(Material.CHEST,false);
                chest().getBlockInventory().clear();p.getInventory().clear();
                chest().getBlockInventory().setItem(0,new ItemStack(Material.DIAMOND));active=true;break;
              case "take":
                if(p==null||count(chest().getBlockInventory())!=1||count(p.getInventory())!=0)throw new IllegalStateException("invalid ownership");
                chest().getBlockInventory().clear();p.getInventory().setItem(0,new ItemStack(Material.DIAMOND));break;
              case "read":
                if(p==null)throw new IllegalStateException("no player");
                getLogger().info("LAB_OWNER chest="+count(chest().getBlockInventory())+" player="+count(p.getInventory()));break;
              default:return false;
            }
            getLogger().info("LAB_OK "+args[0]);
        }catch(Exception e){getLogger().warning("LAB_ERROR "+e);}
        return true;
    }
}
