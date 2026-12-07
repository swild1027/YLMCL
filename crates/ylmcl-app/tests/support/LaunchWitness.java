import java.nio.file.*;
import java.util.List;

public class LaunchWitness {
    public static void main(String[] args) throws Exception {
        List<String> argv = List.of(args);
        Path game = Path.of(value(argv, "--gameDir"));
        Path assets = Path.of(value(argv, "--assetsDir"));
        if (!Files.isSameFile(Path.of("."), game) ||
            !Files.isRegularFile(assets.resolve("indexes").resolve(value(argv, "--index") + ".json"))) {
            throw new IllegalStateException("Wrong working directory or asset index");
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
