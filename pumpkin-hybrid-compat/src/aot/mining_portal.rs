use super::{bytecode, compile_only, digest, native, prepare_cached};
use crate::{Result, worldgen::mining_artifact};
use cafebabe::{
    ClassFile,
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable},
};
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, MemFlagsData, UserFuncName, types},
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use cranelift_object::ObjectModule;
use std::{
    io::{Cursor, Read, Seek},
    path::{Path, PathBuf},
    sync::Arc,
};

const PREFIX: &str = "net/mrpup/everyminingdimension/block";
pub const ATTACHMENT: &str = "everyminingdimension:overworld_portal_pos";
type Invoke = unsafe extern "C" fn(i32, i32, *const [i32; 6], *mut [f64; 3]) -> i32;

#[derive(Clone, Copy)]
pub enum PortalKind {
    Overworld,
    Nether,
    End,
}

impl PortalKind {
    pub const ALL: [Self; 3] = [Self::Overworld, Self::Nether, Self::End];

    pub const fn dimension(self) -> &'static str {
        match self {
            Self::Overworld => "everyminingdimension:overworld_mining_dimension",
            Self::Nether => "everyminingdimension:nether_mining_dimension",
            Self::End => "everyminingdimension:end_mining_dimension",
        }
    }

    pub const fn block(self) -> &'static str {
        match self {
            Self::Overworld => "everyminingdimension:teleport_overworld_mining_dimension",
            Self::Nether => "everyminingdimension:teleport_nether_mining_dimension",
            Self::End => "everyminingdimension:teleport_end_mining_dimension",
        }
    }

    fn class(self) -> &'static str {
        match self {
            Self::Overworld => "OverworldMiningTeleport",
            Self::Nether => "NetherMiningTeleport",
            Self::End => "EndMiningTeleport",
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::Overworld => "pumpkin_aot_mining_overworld",
            Self::Nether => "pumpkin_aot_mining_nether",
            Self::End => "pumpkin_aot_mining_end",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum PortalTrip {
    Enter([f64; 3]),
    Return([f64; 3]),
}

pub struct PreparedMiningPortals {
    entries: [Invoke; 3],
    _library: libloading::Library,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedMiningPortals {
    pub fn trip(
        &self,
        kind: PortalKind,
        world: &str,
        clicked: [i32; 3],
        return_position: [i32; 3],
    ) -> Option<PortalTrip> {
        let [x, y, z] = clicked;
        let [rx, ry, rz] = return_position;
        let positions = [x, y, z, rx, ry, rz];
        let mut destination = [0.0; 3];
        // SAFETY: The emitter only reads the six coordinates and writes three doubles.
        let action = unsafe {
            (self.entries[kind as usize])(
                i32::from(world == "minecraft:overworld"),
                i32::from(world == kind.dimension()),
                &positions,
                &mut destination,
            )
        };
        match action {
            1 => Some(PortalTrip::Enter(destination)),
            2 => Some(PortalTrip::Return(destination)),
            _ => None,
        }
    }
}

pub fn prepare_mining_portals(jar: &Path, cache: &Path) -> Result<PreparedMiningPortals> {
    let ((library, entries), module, cache_hit) = prepare_cached(
        jar,
        cache,
        include_bytes!("mining_portal.rs"),
        compile_only(|file| {
            if digest(&mut *file)? != mining_artifact()[2] {
                return Err("Se esperaba el JAR original de Every Mining Dimension".into());
            }
            file.rewind()?;
            let mut bytes = Vec::new();
            file.take(1024 * 1024).read_to_end(&mut bytes)?;
            Ok(bytes)
        }),
        emit,
        |path, _| {
            let library = native::load_library(path)?;
            let mut entries = Vec::new();
            for kind in PortalKind::ALL {
                // SAFETY: emit declares all entry points with the same Invoke signature.
                entries.push(unsafe { *library.get::<Invoke>(kind.symbol().as_bytes())? });
            }
            let entries = entries
                .try_into()
                .map_err(|_| "Faltan destinos de minería")?;
            Ok((library, entries))
        },
    )?;
    Ok(PreparedMiningPortals {
        entries,
        _library: library,
        module,
        cache_hit,
    })
}

fn op_at<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    method: &str,
    offset: usize,
) -> Result<&'a Opcode<'bytes>> {
    let method = class
        .methods
        .iter()
        .find(|entry| entry.name == method)
        .ok_or_else(|| format!("{}: falta {method}", class.this_class))?;
    let body = bytecode::code_body(method)?;
    body.bytecode
        .as_ref()
        .and_then(|code| code.opcodes.iter().find(|(pc, _)| *pc == offset))
        .map(|(_, opcode)| opcode)
        .ok_or_else(|| {
            format!(
                "{}.{}@{offset}: falta la instrucción",
                class.this_class, method.name
            )
            .into()
        })
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    use Opcode::*;
    let mut jar = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut object = native::new_module(target)?;
    for kind in PortalKind::ALL {
        let name = format!("{PREFIX}/{}", kind.class());
        let bytes = bytecode::read_entry(&mut jar, &format!("{name}.class"), 16 * 1024)?;
        let class = cafebabe::parse_class(&bytes)?;
        let branch = |offset| op_at(&class, "useWithoutItem", offset);
        let teleport = |offset| op_at(&class, "teleportPlayer", offset);
        let (_, mining_key) = kind.dimension().split_once(':').expect("namespaced key");
        if *class.this_class != name {
            return Err(format!("{name}: identidad de clase inesperada").into());
        }
        for (offset, expected) in [
            (20, "minecraft"),
            (22, "overworld"),
            (35, "everyminingdimension"),
            (37, mining_key),
        ] {
            let opcode = branch(offset)?;
            if !matches!(opcode, Ldc(Loadable::LiteralConstant(LiteralConstant::String(value))) if value == expected)
            {
                return Err(format!("{name}.useWithoutItem@{offset}: se esperaba {expected:?}, encontrado {opcode:?}").into());
            }
        }
        let jumps = (branch(56)?, branch(80)?, teleport(33)?, teleport(103)?);
        if !matches!(jumps, (Ifeq(15), Ifeq(15), Ifeq(56), Ifnull(14))) {
            return Err(
                format!("{name}: saltos de teletransporte incompatibles: {jumps:?}").into(),
            );
        }
        let Bipush(height) = teleport(45)? else {
            return Err(format!("{name}.teleportPlayer@45: altura no admitida").into());
        };
        let center = |offset| -> Result<f64> {
            match teleport(offset)? {
                Ldc2W(Loadable::LiteralConstant(LiteralConstant::Double(value))) => Ok(*value),
                _ => Err(
                    format!("{name}.teleportPlayer@{offset}: desplazamiento no admitido").into(),
                ),
            }
        };
        emit_trip(
            &mut object,
            kind.symbol(),
            *height,
            [center(133)?, center(149)?],
        )?;
    }
    Ok(object.finish().emit()?)
}

fn emit_trip(object: &mut ObjectModule, symbol: &str, height: i8, center: [f64; 2]) -> Result<()> {
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut context = object.make_context();
    context
        .func
        .signature
        .params
        .extend([types::I32, types::I32, pointer, pointer].map(AbiParam::new));
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(types::I32));
    let function = object.declare_function(symbol, Linkage::Export, &context.func.signature)?;
    context.func.name = UserFuncName::user(0, function.as_u32());
    let mut frontend = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut context.func, &mut frontend);
    let entry = b.create_block();
    let enter = b.create_block();
    let check_return = b.create_block();
    let outside = b.create_block();
    let back = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let [overworld, mining, coords, out] = b.block_params(entry) else {
        return Err("Firma de teletransporte inválida".into());
    };
    let (overworld, mining, coords, out) = (*overworld, *mining, *coords, *out);
    b.ins().brif(overworld, enter, &[], check_return, &[]);
    b.switch_to_block(check_return);
    b.ins().brif(mining, back, &[], outside, &[]);
    b.switch_to_block(outside);
    let pass = b.ins().iconst(types::I32, 0);
    b.ins().return_(&[pass]);
    for (block, base, action) in [(enter, 0, 1), (back, 12, 2)] {
        b.switch_to_block(block);
        for (index, offset) in [Some(center[0]), None, Some(center[1])]
            .into_iter()
            .enumerate()
        {
            let axis = index as i32;
            let value = if base == 0 && axis == 1 {
                b.ins().f64const(f64::from(height))
            } else {
                let component =
                    b.ins()
                        .load(types::I32, MemFlagsData::new(), coords, base + 4 * axis);
                b.ins().fcvt_from_sint(types::F64, component)
            };
            let value = if let Some(offset) = offset {
                let offset = b.ins().f64const(offset);
                b.ins().fadd(value, offset)
            } else {
                value
            };
            b.ins().store(MemFlagsData::new(), value, out, 8 * axis);
        }
        let status = b.ins().iconst(types::I32, action);
        b.ins().return_(&[status]);
    }
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut context)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "set PUMPKIN_WORLDGEN_MINING_JAR to Every Mining Dimension Fabric 3.0.0"]
    fn original_portals_match_the_java_trip_coordinates() {
        let jar = PathBuf::from(std::env::var_os("PUMPKIN_WORLDGEN_MINING_JAR").unwrap());
        let scratch = tempfile::tempdir().unwrap();
        for expected_hit in [false, true] {
            let portals = prepare_mining_portals(&jar, scratch.path()).unwrap();
            assert_eq!(portals.cache_hit, expected_hit);
            let clicked = [10, 200, -6];
            let attached = [-17, -50, 23];
            for kind in PortalKind::ALL {
                assert_eq!(
                    portals.trip(kind, "minecraft:overworld", clicked, attached),
                    Some(PortalTrip::Enter([10.5, 64.0, -5.5]))
                );
                assert_eq!(
                    portals.trip(kind, kind.dimension(), clicked, attached),
                    Some(PortalTrip::Return([-16.5, -50.0, 23.5]))
                );
                assert_eq!(
                    portals.trip(kind, "minecraft:the_nether", clicked, attached),
                    None
                );
            }
        }
    }
}
