use super::{bytecode, digest, native, prepare_cached};
use crate::Result;
use cafebabe::{
    MethodInfo,
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable},
};
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, MemFlagsData, UserFuncName, condcodes::IntCC, types},
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::Arc,
};

const CLASS_ENTRY: &str = "dev/mrsnowy/teleport_commands/commands/worldspawn.class";
const CLASS_HASH: &str = "acff971c906b43e90bdf8fb91f44f72e0b0da4c30f5d45e3e009217f90f2257a";
const SYMBOL: &str = "pumpkin_aot_world_spawn";

type FindSafe = unsafe extern "C" fn(*mut c_void, *const i32, *mut i32) -> i32;
type Plan =
    unsafe extern "C" fn(*mut c_void, FindSafe, i32, i32, *const i32, *const i32, *mut f64) -> i32;

#[derive(Debug, PartialEq)]
pub enum WorldSpawnAction {
    NoSafeLocation,
    AlreadyThere,
    Teleport([f64; 3]),
}

struct Loaded {
    plan: Plan,
    literal: String,
    _library: libloading::Library,
}

pub struct PreparedWorldSpawn {
    loaded: Loaded,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedWorldSpawn {
    pub fn literal(&self) -> &str {
        &self.loaded.literal
    }

    pub fn plan<F>(
        &self,
        force: Option<bool>,
        same_world: bool,
        player: [i32; 3],
        spawn: [i32; 3],
        find: F,
    ) -> Result<WorldSpawnAction>
    where
        F: FnOnce([i32; 3]) -> Result<Option<[i32; 3]>>,
    {
        let mut output = [0.0; 3];
        let mut lookup = Lookup {
            find: Some(find),
            error: None,
        };
        // SAFETY: emit defines the ABI and only uses the supplied memory before it returns.
        let result = unsafe {
            (self.loaded.plan)(
                (&mut lookup as *mut Lookup<F>).cast(),
                find_safe::<F>,
                force.map_or(-1, i32::from),
                i32::from(same_world),
                player.as_ptr(),
                spawn.as_ptr(),
                output.as_mut_ptr(),
            )
        };
        match result {
            0 => Ok(WorldSpawnAction::NoSafeLocation),
            1 => Ok(WorldSpawnAction::AlreadyThere),
            2 => Ok(WorldSpawnAction::Teleport(output)),
            -1 => Err(lookup
                .error
                .unwrap_or_else(|| "Falló la búsqueda de /worldspawn".into())),
            _ => Err(format!("Estado desconocido en /worldspawn AOT: {result}").into()),
        }
    }
}

struct Lookup<F> {
    find: Option<F>,
    error: Option<Box<dyn std::error::Error>>,
}

unsafe extern "C" fn find_safe<F>(ctx: *mut c_void, spawn: *const i32, safe: *mut i32) -> i32
where
    F: FnOnce([i32; 3]) -> Result<Option<[i32; 3]>>,
{
    // SAFETY: plan holds an exclusive Lookup and passes a full BlockPos array.
    let lookup = unsafe { &mut *ctx.cast::<Lookup<F>>() };
    let spawn = unsafe { *spawn.cast::<[i32; 3]>() };
    let Some(find) = lookup.find.take() else {
        return -1;
    };
    match catch_unwind(AssertUnwindSafe(|| find(spawn))) {
        Ok(Ok(Some(found))) => {
            // SAFETY: emit reserves an aligned output slot of three i32 elements.
            unsafe { safe.cast::<[i32; 3]>().write(found) };
            1
        }
        Ok(Ok(None)) => 0,
        Ok(Err(error)) => {
            lookup.error = Some(error);
            -1
        }
        Err(_) => -1,
    }
}

pub fn prepare_world_spawn(jar: &Path, cache: &Path) -> Result<PreparedWorldSpawn> {
    let (loaded, module, cache_hit) = prepare_cached(
        jar,
        cache,
        include_bytes!("world_spawn.rs"),
        |file, _| {
            let mut archive = zip::ZipArchive::new(file)?;
            let bytes = bytecode::read_entry(&mut archive, CLASS_ENTRY, 64 * 1024)?;
            // shortcut: the first lowering verifies the exact command class until its
            // Brigadier registration, lambda bootstrap and chat operations are translated.
            if digest(bytes.as_slice())? != CLASS_HASH {
                return Err(
                    format!("{CLASS_ENTRY}: clase fuera del perfil /worldspawn AOT").into(),
                );
            }
            Ok(bytes)
        },
        emit,
        |path, bytes| {
            let literal = read_command(bytes)?.literal;
            let library = native::load_library(path)?;
            // SAFETY: emit generates this exact signature.
            let plan = unsafe { *library.get::<Plan>(SYMBOL.as_bytes())? };
            Ok(Loaded {
                plan,
                literal,
                _library: library,
            })
        },
    )?;
    Ok(PreparedWorldSpawn {
        loaded,
        module,
        cache_hit,
    })
}

struct Command {
    literal: String,
    default_force: i64,
    safe_offsets: [f64; 2],
    force_offsets: [f64; 2],
}

fn steps<'a, 'b>(method: &'a MethodInfo<'b>) -> Result<&'a [(usize, Opcode<'b>)]> {
    let mut bodies = method
        .attributes
        .iter()
        .filter_map(|attr| match &attr.data {
            cafebabe::attributes::AttributeData::Code(body) => Some(body),
            _ => None,
        });
    let body = bodies.next().ok_or("Falta cuerpo de comando")?;
    if bodies.next().is_some() {
        return Err("Cuerpos de comando duplicados".into());
    }
    Ok(&body
        .bytecode
        .as_ref()
        .ok_or("Falta bytecode de comando")?
        .opcodes)
}

fn read_command(bytes: &[u8]) -> Result<Command> {
    let class = cafebabe::parse_class(bytes)?;
    let method = |name| {
        class
            .methods
            .iter()
            .find(|method| method.name == name)
            .ok_or_else(|| format!("{CLASS_ENTRY}: falta {name}"))
    };
    let register = steps(method("register")?)?;
    let Some((1, Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::String(literal))))) =
        register.get(1)
    else {
        return Err("Literal de /worldspawn fuera del perfil".into());
    };
    let default = steps(method("lambda$register$0")?)?;
    let default_force = match default.iter().find(|(offset, _)| *offset == 12) {
        Some((_, Opcode::Iconst0)) => 0,
        Some((_, Opcode::Iconst1)) => 1,
        _ => return Err("Argumento por defecto de /worldspawn fuera del perfil".into()),
    };
    let body = steps(method("toWorldSpawn")?)?;
    let coordinate_offset = |address| match body.iter().find(|(offset, _)| *offset == address) {
        Some((_, Opcode::Ldc2W(Loadable::LiteralConstant(LiteralConstant::Double(delta))))) => {
            Ok(*delta)
        }
        _ => Err(format!(
            "toWorldSpawn@{address}: falta el desplazamiento de coordenada"
        )),
    };
    Ok(Command {
        literal: literal.to_string(),
        default_force,
        safe_offsets: [coordinate_offset(114)?, coordinate_offset(130)?],
        force_offsets: [coordinate_offset(350)?, coordinate_offset(364)?],
    })
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    use cranelift_codegen::ir::{StackSlotData, StackSlotKind};

    let command = read_command(bytes)?;
    let mut object = native::new_module(target)?;
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut context = object.make_context();
    context.func.signature.params.extend(
        [
            pointer,
            pointer,
            types::I32,
            types::I32,
            pointer,
            pointer,
            pointer,
        ]
        .map(AbiParam::new),
    );
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(types::I32));
    let function = object.declare_function(SYMBOL, Linkage::Export, &context.func.signature)?;
    context.func.name = UserFuncName::user(0, function.as_u32());
    let mut lookup_signature = object.make_signature();
    lookup_signature
        .params
        .extend([pointer; 3].map(AbiParam::new));
    lookup_signature.returns.push(AbiParam::new(types::I32));

    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = b.create_block();
    let check = b.create_block();
    let destination = b.create_block();
    let return_status = b.create_block();
    let teleport = b.create_block();
    let selected = b.append_block_param(destination, pointer);
    let status = b.append_block_param(return_status, types::I32);
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let params = b.block_params(entry);
    let [ctx, callback, force, same_world, player, spawn, output] = params else {
        return Err("Firma incompatible de /worldspawn".into());
    };
    let (ctx, callback, force, same_world, player, spawn, output) = (
        *ctx,
        *callback,
        *force,
        *same_world,
        *player,
        *spawn,
        *output,
    );
    let default_argument = b.ins().icmp_imm_s(IntCC::Equal, force, -1);
    let implicit_force = b.ins().iconst(types::I32, command.default_force);
    let force = b.ins().select(default_argument, implicit_force, force);
    let explicit = b.ins().icmp_imm_s(IntCC::NotEqual, force, 0);
    b.ins()
        .brif(explicit, destination, &[spawn.into()], check, &[]);

    b.switch_to_block(check);
    let slot = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 12, 2));
    let safe = b.ins().stack_addr(pointer, slot, 0);
    let lookup_signature = b.import_signature(lookup_signature);
    let call = b
        .ins()
        .call_indirect(lookup_signature, callback, &[ctx, spawn, safe]);
    let lookup = b.inst_results(call)[0];
    let found = b.ins().icmp_imm_s(IntCC::Equal, lookup, 1);
    b.ins().brif(
        found,
        destination,
        &[safe.into()],
        return_status,
        &[lookup.into()],
    );

    b.switch_to_block(destination);
    let mut equals = b.ins().icmp_imm_s(IntCC::NotEqual, same_world, 0);
    let values = [0, 4, 8].map(|offset| {
        let value = b
            .ins()
            .load(types::I32, MemFlagsData::new(), selected, offset);
        let current = b
            .ins()
            .load(types::I32, MemFlagsData::new(), player, offset);
        let equal = b.ins().icmp(IntCC::Equal, value, current);
        equals = b.ins().band(equals, equal);
        value
    });
    let already_there = b.ins().iconst(types::I32, 1);
    b.ins().brif(
        equals,
        return_status,
        &[already_there.into()],
        teleport,
        &[],
    );

    b.switch_to_block(teleport);
    for (axis, (value, offset)) in values.into_iter().zip([0, 8, 16]).enumerate() {
        let mut value = b.ins().fcvt_from_sint(types::F64, value);
        if axis != 1 {
            let index = axis / 2;
            let safe_offset = b.ins().f64const(command.safe_offsets[index]);
            let force_offset = b.ins().f64const(command.force_offsets[index]);
            let delta = b.ins().select(explicit, force_offset, safe_offset);
            value = b.ins().fadd(value, delta);
        }
        b.ins().store(MemFlagsData::new(), value, output, offset);
    }
    let moved = b.ins().iconst(types::I32, 2);
    b.ins().return_(&[moved]);

    b.switch_to_block(return_status);
    b.ins().return_(&[status]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut context)?;
    Ok(object.finish().emit()?)
}
