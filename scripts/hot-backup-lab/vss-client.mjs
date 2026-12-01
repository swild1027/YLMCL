import net from "node:net";
import { createInterface } from "node:readline";
export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

export function shadowPath(device, absolute) {
  if (
    !/^\\\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy\d+$/i.test(
      device,
    ) ||
    !/^[A-Z]:\\/i.test(absolute)
  )
    throw Error("Unexpected volume or shadow device");
  return device + absolute.slice(2);
}

// The only privileged peer is the manually started PowerShell client. The full Java / Rust
// workload stays in the ordinary-user process. There are no arbitrary paths or commands.
export async function listen(runId) {
  if (!/^[0-9a-f]{32}$/.test(runId)) throw Error("Invalid benchmark ID");
  let connected,
    closed = false,
    pending = null,
    peer;
  const ready = new Promise((r) => {
    connected = r;
  });
  const server = net.createServer((socket) => {
    peer = socket;
    server.close();
    connected();
    const lines = createInterface({ input: socket });
    lines.on("line", (line) => {
      if (!pending) return;
      try {
        pending.resolve(JSON.parse(line));
      } catch (e) {
        pending.reject(e);
      }
      pending = null;
    });
    socket.on("error", () => {});
    socket.on("close", () => {
      closed = true;
      pending?.reject(Error("Administrator probe disconnected"));
      pending = null;
    });
  });
  await new Promise((r, j) => {
    server.once("error", j);
    server.listen("\\\\.\\pipe\\ylmcl-vss-" + runId, r);
  });
  return {
    async command(op) {
      if (!["make", "drop", "usage"].includes(op))
        throw Error("Unsupported probe operation");
      let timer;
      try {
        await Promise.race([
          ready,
          new Promise((_, j) => {
            timer = setTimeout(
              () => j(Error("Administrator probe not connected")),
              60000,
            );
          }),
        ]);
        clearTimeout(timer);
        if (pending || closed) throw Error("No available probe connection");
        return await new Promise((resolve, reject) => {
          pending = { resolve, reject };
          timer = setTimeout(() => {
            pending = null;
            peer.destroy();
            reject(Error("VSS operation timed out"));
          }, 60000);
          peer.write(op + "\n");
        });
      } finally {
        clearTimeout(timer);
      }
    },
    close() {
      if (peer && !closed) peer.end("quit\n");
      else if (server.listening) server.close();
    },
  };
}
