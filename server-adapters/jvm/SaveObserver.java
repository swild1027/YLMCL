package org.ylmcl.capture;

import java.lang.instrument.ClassFileTransformer;
import java.security.ProtectionDomain;
import java.util.*;
import org.ylmcl.capture.asm.*;
import static org.ylmcl.capture.asm.Opcodes.*;

/** Observe the loader's actual classes at definition, never patch a distribution on disk. */
final class SaveObserver implements ClassFileTransformer {
  private static final String LINK = "ylmcl$linkSaveObserver";
  private static final String SIGNATURE = "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;"
      + "Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;";
  private static final Set<String> STORAGE = new HashSet<>(Arrays.asList(
      "appeng/core/worlddata/AESavedData", "appeng/core/worlddata/GridStorageSaveData",
      "net/minecraft/world/level/chunk/storage/IOWorker", "net/minecraft/class_4698",
      "net/minecraft/world/level/chunk/storage/RegionFileStorage", "net/minecraft/class_2867",
      "net/minecraft/server/level/ChunkMap", "net/minecraft/class_3898",
      "net/minecraft/world/level/storage/PlayerDataStorage", "net/minecraft/class_29",
      "net/minecraft/world/level/storage/LevelStorageSource$LevelStorageAccess",
      "net/minecraft/class_32$class_5143",
      "net/minecraft/world/level/saveddata/SavedData", "net/minecraft/class_18",
      "net/minecraft/world/level/storage/DimensionDataStorage", "net/minecraft/class_26",
      "net/minecraft/world/level/storage/SavedDataStorage",
      "net/minecraft/world/level/chunk/storage/EntityStorage", "net/minecraft/class_5565",
      "ca/spottedleaf/moonrise/patches/chunk_system/io/RegionFileIOThread$ChunkDataTask",
      "ca/spottedleaf/moonrise/patches/chunk_system/io/MoonriseRegionFileIO$ChunkIOTask",
      "ca/spottedleaf/moonrise/patches/chunk_system/scheduling/NewChunkHolder"));

  private static boolean is(String name, String... names) {
    for (String n : names) if (n.equals(name)) return true;
    return false;
  }

  @Override
  public byte[] transform(ClassLoader loader, String name, Class<?> prior,
                          ProtectionDomain domain, byte[] code) {
    if (name == null || loader == null || !(name.startsWith("net/minecraft/")
        || name.startsWith("net/neoforged/") || name.startsWith("ca/spottedleaf/moonrise/")
        || name.startsWith("org/krripe/beconomy/") || name.startsWith("appeng/core/worlddata/"))) return null;
    boolean ledger = name.equals("org/krripe/beconomy/config/ConfigManager");
    boolean neo = name.equals("net/neoforged/neoforge/common/IOUtilities");
    boolean nbt = is(name, "net/minecraft/nbt/NbtIo", "net/minecraft/class_2507");
    boolean level = is(name, "net/minecraft/server/level/ServerLevel", "net/minecraft/class_3218");
    boolean region = is(name, "net/minecraft/world/level/chunk/storage/RegionFile", "net/minecraft/class_2861");
    if (!nbt && !level && !region && !neo && !ledger && !STORAGE.contains(name)) return null;
    try {
      if (SaveTrace.class.getClassLoader() != null) return null;
      ClassReader reader = new ClassReader(code);
      // No control flow changes. Preserve stack maps, exception handlers and all return values.
      ClassWriter out = new ClassWriter(reader, ClassWriter.COMPUTE_MAXS);
      Set<String> found = new HashSet<>();
      Handle link = new Handle(H_INVOKESTATIC, name, LINK, SIGNATURE, false);
      reader.accept(new ClassVisitor(ASM9, out) {
        @Override
        public MethodVisitor visitMethod(int access, String method, String desc, String sig, String[] ex) {
          MethodVisitor target = super.visitMethod(access, method, desc, sig, ex);
          if (method.equals(LINK)) throw new IllegalStateException("Duplicate observation link");
          boolean aeSave = name.equals("appeng/core/worlddata/AESavedData")
              && is(method, "save", "m_77757_", "method_125") && desc.equals("(Ljava/io/File;)V");
          boolean balance = ledger && method.equals("setBalance")
              && desc.equals("(Ljava/util/UUID;Ljava/math/BigDecimal;Ljava/lang/String;)V");
          if (balance) found.add("balance");
          boolean dirt = (access & ACC_STATIC) == 0 && desc.equals("(Z)V")
              && is(name, "net/minecraft/world/level/saveddata/SavedData", "net/minecraft/class_18")
              && is(method, "setDirty", "method_78", "m_77760_");
          boolean file = (nbt || neo) && (access & ACC_STATIC) != 0
              && is(method, "writeCompressed", "method_30614", "m_128944_", "writeNbtCompressed")
              && desc.matches("\\(Lnet/minecraft/(nbt/CompoundTag|class_2487);Ljava/(io/File|nio/file/Path);\\)V");
          boolean world = level && (access & ACC_STATIC) == 0
              && is(method, "save", "method_14176", "m_8643_")
              && desc.matches("\\(Lnet/minecraft/(util/ProgressListener|class_3536);ZZZ?\\)V");
          boolean chunk = region && (access & ACC_STATIC) == 0
              && is(method, "write", "method_21874", "m_63654_")
              && desc.matches("\\(Lnet/minecraft/(world/level/ChunkPos|class_1923);Ljava/nio/ByteBuffer;\\)V");
          boolean clear = region && (access & ACC_STATIC) == 0 &&
              is(method, "clear", "method_31740", "m_156613_") &&
              desc.matches("\\(Lnet/minecraft/(world/level/ChunkPos|class_1923);\\)V");
          boolean io = chunk || clear || (region && (access & ACC_STATIC) == 0 &&
              is(method, "flush", "method_26981", "m_63637_") && desc.equals("()V"));
          if (file) found.add(neo ? "neo" : "nbt");
          if (world) found.add("level");
          if (chunk) found.add("region");
          if (!file && !world && !io && !balance && !STORAGE.contains(name)) return target;
          return new MethodVisitor(ASM9, target) {
            private void emit(String op, String descriptor) {
              mv.visitInvokeDynamicInsn(op, descriptor, link);
            }
            @Override public void visitCode() {
              super.visitCode();
              if (file || world || io || balance) emit("enter", "()V");
              if (dirt) {
                mv.visitVarInsn(ALOAD, 0);
                mv.visitVarInsn(ILOAD, 1);
                emit("dirty", "(Ljava/lang/Object;Z)V");
              }
              if (chunk || clear) {
                mv.visitVarInsn(ALOAD, 0);
                mv.visitVarInsn(ALOAD, 1);
                if (chunk) mv.visitVarInsn(ALOAD, 2);
                else mv.visitInsn(ACONST_NULL);
                emit("region", "(Ljava/lang/Object;Ljava/lang/Object;Ljava/nio/ByteBuffer;)V");
              }
              // Arguments only exist at entry; stack maps can drop all locals at RETURN.
              if (file) {
                mv.visitVarInsn(ALOAD, 0);
                mv.visitVarInsn(ALOAD, 1);
                emit("intent", "(Ljava/lang/Object;Ljava/lang/Object;)V");
              }
              if (world) {
                mv.visitVarInsn(ALOAD, 0);
                mv.visitVarInsn(ILOAD, 2);
                mv.visitVarInsn(ILOAD, 3);
                emit("saving", "(Ljava/lang/Object;ZZ)V");
              }
            }
            @Override public void visitInsn(int opcode) {
              if (opcode == RETURN && (file || world || io || balance)) emit("leave", "()V");
              super.visitInsn(opcode);
            }
            @Override public void visitMethodInsn(int op, String owner, String m, String d, boolean itf) {
              // Additional veto only: error paths such as opening a region can fail
              // before entering the writer. Never parse text or count log successes.
              if (owner.equals("org/slf4j/Logger") && m.equals("error")) {
                mv.visitLdcInsn(name);
                emit("failure", "(Ljava/lang/String;)V");
              }
              // AE2 saves NBT to a sibling and then renames it. Preserve both
              // operands for the callback and pass the original result through.
              boolean rename = aeSave && op == INVOKEVIRTUAL && owner.equals("java/io/File")
                  && m.equals("renameTo") && d.equals("(Ljava/io/File;)Z");
              if (rename) mv.visitInsn(DUP2);
              super.visitMethodInsn(op, owner, m, d, itf);
              if (rename) emit("renamed", "(Ljava/io/File;Ljava/io/File;Z)Z");
            }
          };
        }
      }, 0);
      addLinker(out);
      byte[] result = out.toByteArray();
      SaveTrace.register(loader, found);
      return result;
    } catch (Exception | LinkageError e) {
      System.err.println("YLMCL: save observation unavailable: " + name + " " + e);
      return null;
    }
  }

  // Knot and Paperclip do not expose application class paths to game classes.
  // Resolve each callback once, against the startup agent in the bootstrap loader:
  // new ConstantCallSite(lookup.findStatic(Class.forName(trace, true, null), name, type)).
  private static void addLinker(ClassWriter out) {
    MethodVisitor m = out.visitMethod(ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC, LINK, SIGNATURE, null, null);
    m.visitCode();
    m.visitTypeInsn(NEW, "java/lang/invoke/ConstantCallSite");
    m.visitInsn(DUP);
    m.visitVarInsn(ALOAD, 0);
    m.visitLdcInsn(SaveTrace.class.getName());
    m.visitInsn(ICONST_1);
    m.visitInsn(ACONST_NULL);
    m.visitMethodInsn(INVOKESTATIC, "java/lang/Class", "forName",
        "(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;", false);
    m.visitVarInsn(ALOAD, 1);
    m.visitVarInsn(ALOAD, 2);
    m.visitMethodInsn(INVOKEVIRTUAL, "java/lang/invoke/MethodHandles$Lookup", "findStatic",
        "(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/MethodHandle;", false);
    m.visitMethodInsn(INVOKESPECIAL, "java/lang/invoke/ConstantCallSite", "<init>",
        "(Ljava/lang/invoke/MethodHandle;)V", false);
    m.visitInsn(ARETURN);
    m.visitMaxs(0, 0);
    m.visitEnd();
  }
}
