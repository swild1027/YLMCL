package org.ylmcl.capture;

import java.io.IOException;
import java.lang.reflect.Field;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;

/** The compressed Anvil payload at the RegionFile.write boundary, before the
 * engine consumes the buffer. No live file handles or retained chunk bytes. */
final class RegionProof {
  private final Object file, pos;
  private final byte[] digest;
  private final int length;

  RegionProof(Object file, Object pos, ByteBuffer buffer) throws Exception {
    this.file = file;
    this.pos = pos;
    length = buffer == null ? 0 : buffer.remaining();
    if (buffer == null) digest = null;
    else {
      MessageDigest hash = MessageDigest.getInstance("SHA-256");
      hash.update(buffer.duplicate());
      digest = hash.digest();
    }
  }

  private static int coordinate(Object pos, String name, String intermediary, String srg)
      throws ReflectiveOperationException {
    for (String n : new String[]{name, intermediary, srg}) {
      try {
        return pos.getClass().getField(n).getInt(pos);
      } catch (NoSuchFieldException ignored) {}
    }
    return (Integer)pos.getClass().getMethod(name).invoke(pos);
  }

  private Path path(int x, int z) throws ReflectiveOperationException {
    try {
      return (Path)Bindings.find(file.getClass(), new String[]{"getPath", "method_56566"},
          new Class<?>[0], Path.class).invoke(file);
    } catch (NoSuchMethodException older) {
      for (String name : new String[]{"externalFileDir", "field_20657", "f_63622_"}) {
        try {
          Field dir = file.getClass().getDeclaredField(name);
          dir.setAccessible(true);
          return ((Path)dir.get(file)).resolve("r." + (x >> 5) + "." + (z >> 5) + ".mca");
        } catch (NoSuchFieldException ignored) {}
      }
      throw older;
    }
  }

  static void verify(List<RegionProof> writes, SaveProof proof, Path view, long deadline)
      throws Exception {
    Map<Path,Map<Integer,RegionProof>> latest = new HashMap<>();
    for (RegionProof write : writes) {
      int x = coordinate(write.pos,"x","field_9181","f_45578_");
      int z = coordinate(write.pos,"z","field_9180","f_45579_");
      Path path = write.path(x,z).toAbsolutePath().normalize();
      Path root = proof.rootOf(path);
      Path staged = view.resolve(root.getFileName()).resolve(root.relativize(path));
      latest.computeIfAbsent(staged,k -> new TreeMap<>()).put((x & 31) + 32 * (z & 31),write);
    }
    ByteBuffer header = ByteBuffer.allocate(4096), data = ByteBuffer.allocate(65536);
    MessageDigest hash = MessageDigest.getInstance("SHA-256");
    for (Map.Entry<Path,Map<Integer,RegionProof>> region : latest.entrySet()) {
      try (FileChannel in = FileChannel.open(region.getKey(), StandardOpenOption.READ, LinkOption.NOFOLLOW_LINKS)) {
        header.clear();
        fill(in,header);
        for (Map.Entry<Integer,RegionProof> slot : region.getValue().entrySet()) {
          if (System.nanoTime() - deadline >= 0) throw new IOException("区块校验超时");
          RegionProof entry = slot.getValue();
          int location = header.getInt(slot.getKey()*4);
          if (entry.digest == null) {
            if (location != 0) throw new IOException("区块清除未写入");
            continue;
          }
          long offset = (location >>> 8) * 4096L;
          if (offset < 8192 || entry.length < 5 || entry.length > (location & 255) * 4096)
            throw new IOException("区块位置、长度或外置存储无法核实，请停服取点");
          in.position(offset);
          for (int left = entry.length; left > 0; ) {
            data.clear();
            data.limit(Math.min(left,data.capacity()));
            fill(in,data);
            data.flip();
            left -= data.remaining();
            hash.update(data);
          }
          if (!Arrays.equals(entry.digest, hash.digest()))
            throw new IOException("固定区块内容与本次游戏写入不符");
        }
      }
    }
  }

  private static void fill(FileChannel in, ByteBuffer buffer) throws IOException {
    while (buffer.hasRemaining())
      if (in.read(buffer) <= 0) throw new IOException("固定区块文件不完整");
  }
}
