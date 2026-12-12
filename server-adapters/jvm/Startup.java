package org.ylmcl.capture;

import java.io.File;
import java.lang.instrument.Instrumentation;
import java.util.jar.JarFile;

/** Paperclip, Knot and ModLauncher need not delegate to the application loader.
 * The agent jar contains only our private namespace, including the relocated ASM.
 * No SDK, server jar or external helper goes on the bootstrap search path. */
public final class Startup {
  public static void premain(String arg, Instrumentation instrumentation) {
    try {
      File jar = new File(Startup.class.getProtectionDomain().getCodeSource().getLocation().toURI());
      instrumentation.appendToBootstrapClassLoaderSearch(new JarFile(jar));
      Class.forName("org.ylmcl.capture.Agent", true, null)
          .getMethod("premain", String.class, Instrumentation.class)
          .invoke(null, arg, instrumentation);
    } catch (Exception | LinkageError ex) {
      System.err.println("YLMCL: no compatible capture agent: " + ex);
    }
  }
}
