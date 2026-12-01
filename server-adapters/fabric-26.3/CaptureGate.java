package org.ylmcl.capture;

import java.util.List;
import java.util.Set;
import net.fabricmc.loader.api.FabricLoader;
import org.objectweb.asm.tree.ClassNode;
import org.spongepowered.asm.mixin.extensibility.IMixinConfigPlugin;
import org.spongepowered.asm.mixin.extensibility.IMixinInfo;

/** A retained mod must not patch a different game, or a launch outside the workbench. */
public final class CaptureGate implements IMixinConfigPlugin {
    private boolean matches(String mod, String version) {
        return FabricLoader.getInstance().getModContainer(mod)
            .map(m -> m.getMetadata().getVersion().getFriendlyString().equals(version)).orElse(false);
    }
    public boolean shouldApplyMixin(String target, String mixin) {
        return System.getProperty("ylmcl.capture.session") != null &&
            matches("minecraft", "26.3") && matches("fabricloader", "0.20.1");
    }
    public void onLoad(String pkg) {}
    public String getRefMapperConfig() { return null; }
    public void acceptTargets(Set<String> own, Set<String> others) {}
    public List<String> getMixins() { return null; }
    public void preApply(String name, ClassNode node, String mixin, IMixinInfo info) {}
    public void postApply(String name, ClassNode node, String mixin, IMixinInfo info) {}
}
