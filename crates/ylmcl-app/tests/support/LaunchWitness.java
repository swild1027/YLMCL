import java.nio.file.*;
import java.util.List;

public class LaunchWitness {
    public static void main(String[] args) throws Exception {
        if (System.getProperty("ylmcl.external.fixture") != null) {
            throw new IllegalStateException("External launcher arguments reached this JVM");
        }
        List<String> argv = List.of(args);
        Path game = Path.of(value(argv, "--gameDir"));
        Path assets = Path.of(value(argv, "--assetsDir"));
        if (!Files.isSameFile(Path.of("."), game) ||
            !Files.isRegularFile(assets.resolve("indexes").resolve(value(argv, "--index") + ".json"))) {
            throw new IllegalStateException("Wrong working directory or asset index");
        }
        var vmArgs = java.lang.management.ManagementFactory.getRuntimeMXBean().getInputArguments();
        var policy = vmArgs.stream().filter(s -> s.startsWith("-Xmx") ||
            s.equals("-XX:+UseG1GC") || s.equals("-XX:+UseZGC")).toList();
        Files.writeString(game.resolve("heap-witness.txt"), String.join(" ", policy));
        if (Boolean.getBoolean("ylmcl.test.tuning")) {
            var bean = java.lang.management.ManagementFactory.getPlatformMXBean(com.sun.management.HotSpotDiagnosticMXBean.class);
            for (String pair : List.of("UseG1GC=true", "InitialHeapSize=536870912",
                    "MaxHeapSize=2147483648", "G1PeriodicGCInterval=0")) {
                String[] kv = pair.split("=");
                if (!bean.getVMOption(kv[0]).getValue().equals(kv[1])) {
                    throw new IllegalStateException("Effective JVM setting differs: " + kv[0]);
                }
            }
            Files.writeString(game.resolve("tuning-witness.txt"), "verified");
        }
        Files.writeString(game.resolve("identity-witness.txt"), String.join("\n",
            value(argv, "--username"), value(argv, "--uuid"), value(argv, "--userType")));
        String endpoint = argv.contains("--quickPlayMultiplayer") ? value(argv, "--quickPlayMultiplayer") :
            argv.contains("--server") ? value(argv, "--server") + ":" + value(argv, "--port") : "none";
        Files.writeString(game.resolve("connect-witness.txt"), endpoint);
        Files.writeString(game.resolve("compat-witness.txt"), "ok", StandardOpenOption.CREATE_NEW);
    }
    private static String value(List<String> args, String key) {
        int i = args.indexOf(key);
        if (i < 0 || i + 1 >= args.size()) throw new IllegalArgumentException(key);
        return args.get(i + 1);
    }
}
