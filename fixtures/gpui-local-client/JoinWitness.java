import java.net.*;
import java.nio.file.*;
import java.util.List;

public class JoinWitness {
    static String value(List<String> a, String flag) { return a.get(a.indexOf(flag) + 1); }
    public static void main(String[] args) throws Exception {
        var a = List.of(args);
        String address = a.contains("--quickPlayMultiplayer") ? value(a, "--quickPlayMultiplayer") : value(a, "--server") + ":" + value(a, "--port");
        if (!address.startsWith("127.0.0.1:")) throw new IllegalArgumentException("not the isolated loopback fixture");
        int port = Integer.parseInt(address.substring("127.0.0.1:".length()));
        try (var socket = new Socket("127.0.0.1", port)) {
            socket.setSoTimeout(2000);
            String response = new String(socket.getInputStream().readAllBytes(), java.nio.charset.StandardCharsets.UTF_8);
            if (!response.equals("YLMCL-local-join-fixture")) throw new IllegalStateException("wrong server");
        }
        Files.writeString(Path.of(value(a, "--gameDir"), "join-observation.txt"), address);
    }
}
