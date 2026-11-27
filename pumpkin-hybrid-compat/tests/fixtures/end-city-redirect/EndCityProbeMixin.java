package probe.endcity.mixin;

import com.llamalad7.mixinextras.sugar.Local;
import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructurePiece;
import net.minecraft.world.level.levelgen.structure.structures.EndCityPieces;
import net.minecraft.world.level.levelgen.structure.structures.EndCityStructure;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/** Keeps vanilla's End cities at x >= 0 and below the dimension's top; drops the others. */
@Mixin(EndCityStructure.class)
public class EndCityProbeMixin {
    @Redirect(method = "generatePieces", at = @At(value = "INVOKE", target = "Lnet/minecraft/world/level/levelgen/structure/structures/EndCityPieces;startHouseTower(Lnet/minecraft/world/level/levelgen/structure/templatesystem/StructureTemplateManager;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/Rotation;Ljava/util/List;Lnet/minecraft/util/RandomSource;)V"))
    private void probe(StructureTemplateManager manager, BlockPos pos, Rotation rotation, List<StructurePiece> pieces, RandomSource random, @Local(argsOnly = true) Structure.GenerationContext context) {
        if (pos.getX() >= 0 && pos.getY() < context.heightAccessor().getMaxY()) {
            EndCityPieces.startHouseTower(manager, pos, rotation, pieces, random);
        }
    }
}
