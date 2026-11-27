package probe.bbec;

import java.lang.reflect.Field;
import java.util.List;
import net.architects.BigEndCitiesMod.Generator.BiggerEndCityGenerator;
import net.architects.BigEndCitiesMod.Generator.CityShape;
import net.minecraft.core.BlockPos;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.levelgen.structure.StructurePiece;
import net.minecraft.world.level.levelgen.structure.TemplateStructurePiece;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Prints each layout the generator makes: origin, shape and pieces. */
@Mixin(BiggerEndCityGenerator.class)
public class DumpMixin {
    @Inject(method = "startHouseTower(Lnet/minecraft/world/level/levelgen/structure/templatesystem/StructureTemplateManager;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/Rotation;Ljava/util/List;Lnet/minecraft/util/RandomSource;ILnet/architects/BigEndCitiesMod/Generator/CityShape;)V", at = @At("TAIL"))
    private static void dump(StructureTemplateManager manager, BlockPos origin, Rotation rotation, List<StructurePiece> pieces, RandomSource random, int maxY, CityShape shape, CallbackInfo ci) {
        StringBuilder out = new StringBuilder("BBECPROBE " + origin.getX() + " " + origin.getY() + " " + origin.getZ() + " " + rotation + " " + maxY + " " + shape.name + " " + pieces.size());
        try {
            Field name = TemplateStructurePiece.class.getDeclaredField("templateName");
            name.setAccessible(true);
            for (StructurePiece piece : pieces) {
                TemplateStructurePiece t = (TemplateStructurePiece) piece;
                BlockPos at = t.templatePosition();
                out.append("\nBBECPIECE ").append(name.get(t)).append(' ').append(at.getX()).append(' ').append(at.getY()).append(' ').append(at.getZ()).append(' ').append(t.getRotation());
            }
        } catch (ReflectiveOperationException e) {
            out.append(" ").append(e);
        }
        System.out.println(out);
    }
}
