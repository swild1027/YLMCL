package org.ylmcl.capture.mixin;

import java.util.function.BooleanSupplier;
import net.minecraft.server.dedicated.DedicatedServer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import org.ylmcl.capture.FabricCapture;

@Mixin(value = DedicatedServer.class, remap = false)
abstract class DedicatedTick {
    @Unique private final FabricCapture ylmcl$capture = new FabricCapture();

    @Inject(method = "tickServer(Ljava/util/function/BooleanSupplier;)V", at = @At("RETURN"))
    private void ylmcl$afterTick(BooleanSupplier budget, CallbackInfo callback) {
        ylmcl$capture.poll((DedicatedServer)(Object)this);
    }
}
