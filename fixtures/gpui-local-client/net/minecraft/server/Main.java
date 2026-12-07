package net.minecraft.server;
import java.io.*;
import java.net.*;
import java.nio.file.*;
import java.util.Properties;

public class Main {
    public static void main(String[] args) throws Exception {
        var properties = new Properties();
        try (var input = Files.newInputStream(Path.of("server.properties"))) { properties.load(input); }
        int port = Integer.parseInt(properties.getProperty("server-port"));
        try (var server = new ServerSocket(port, 4, InetAddress.getByName("127.0.0.1"))) {
            Thread receiver = new Thread(() -> {
                try {
                    while (!server.isClosed()) try (var incoming = server.accept()) {
                        incoming.getOutputStream().write("YLMCL-local-join-fixture".getBytes(java.nio.charset.StandardCharsets.UTF_8));
                    }
                } catch (IOException e) { if (!server.isClosed()) throw new UncheckedIOException(e); }
            });
            receiver.setDaemon(true);
            receiver.start();
            Thread cleanup = new Thread(() -> { try { Thread.sleep(240000); } catch (InterruptedException e) {} System.exit(0); });
            cleanup.setDaemon(true);
            cleanup.start();
            System.out.println("[Server thread/INFO]: Done (0.01s)! For help, type help");
            var input = new BufferedReader(new InputStreamReader(System.in));
            for (String line; (line = input.readLine()) != null;) {
                if (line.equals("stop")) break;
                Files.writeString(Path.of("terminal-commands.txt"), line + "\n",
                    StandardOpenOption.CREATE, StandardOpenOption.APPEND);
            }
        }
    }
}
