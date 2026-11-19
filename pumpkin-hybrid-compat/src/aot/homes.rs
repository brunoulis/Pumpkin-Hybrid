use super::{bytecode, digest, native, prepare_cached};
use crate::Result;
use cafebabe::{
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
    path::{Path, PathBuf},
    sync::Arc,
};

const ENTRY: &str = "dev/mrsnowy/teleport_commands/commands/home.class";
const CLASS_HASH: &str = "c3594e329453cdb7bdc06a7eba5aef230f6ced42482701616bf76719962f56bb";
const FIRST: &str = "pumpkin_aot_home_default";
const DESTINATION: &str = "pumpkin_aot_home_destination";

type First = unsafe extern "C" fn(i32) -> i32;
type Destination = unsafe extern "C" fn(i32, *const i32, *const i32, *mut f64) -> i32;

struct Loaded {
    literals: [String; 2],
    first: First,
    destination: Destination,
    _library: libloading::Library,
}

pub struct PreparedHomes {
    loaded: Loaded,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedHomes {
    pub fn literals(&self) -> [&str; 2] {
        self.loaded.literals.each_ref().map(String::as_str)
    }

    pub fn becomes_default(&self, count: usize) -> bool {
        let Ok(count) = i32::try_from(count) else {
            return false;
        };
        // SAFETY: emit defines this signature and the loaded library owns the function.
        unsafe { (self.loaded.first)(count) == 1 }
    }

    pub fn destination(
        &self,
        same_world: bool,
        current: [i32; 3],
        saved: [i32; 3],
    ) -> Option<[f64; 3]> {
        let mut output = [0.0; 3];
        // SAFETY: the generated function reads three i32 values and writes up to three f64 values.
        let status = unsafe {
            (self.loaded.destination)(
                i32::from(same_world),
                current.as_ptr(),
                saved.as_ptr(),
                output.as_mut_ptr(),
            )
        };
        (status == 1).then_some(output)
    }
}

pub fn prepare_homes(jar: &Path, cache: &Path) -> Result<PreparedHomes> {
    let (loaded, module, cache_hit) = prepare_cached(
        jar,
        cache,
        include_bytes!("homes.rs"),
        |file, _| {
            let mut zip = zip::ZipArchive::new(file)?;
            let bytes = bytecode::read_entry(&mut zip, ENTRY, 128 * 1024)?;
            // shortcut: pin the command graph until Brigadier registration and the remaining methods are lowered.
            if digest(bytes.as_slice())? != CLASS_HASH {
                return Err("Se esperaba home.class del perfil Teleport Commands 1.3.5".into());
            }
            Ok(bytes)
        },
        emit,
        |path, bytes| {
            let literals = profile(bytes)?.literals;
            let library = native::load_library(path)?;
            // SAFETY: emit defines these symbols with these signatures.
            let (first, destination) = unsafe {
                (
                    *library.get::<First>(FIRST.as_bytes())?,
                    *library.get::<Destination>(DESTINATION.as_bytes())?,
                )
            };
            Ok(Loaded {
                literals,
                first,
                destination,
                _library: library,
            })
        },
    )?;
    Ok(PreparedHomes {
        loaded,
        module,
        cache_hit,
    })
}

struct Profile {
    literals: [String; 2],
    first: i64,
    offsets: [f64; 2],
}

fn profile(bytes: &[u8]) -> Result<Profile> {
    let class = cafebabe::parse_class(bytes)?;
    let code_at = |name: &str, offset| -> Result<&Opcode<'_>> {
        let method = class
            .methods
            .iter()
            .find(|method| method.name == name)
            .ok_or_else(|| format!("home.class: falta {name}"))?;
        bytecode::code_body(method)?
            .bytecode
            .as_ref()
            .and_then(|code| code.opcodes.iter().find(|(at, _)| *at == offset))
            .map(|(_, opcode)| opcode)
            .ok_or_else(|| format!("home.{name}@{offset}: falta instrucción").into())
    };
    let literal = |offset| -> Result<String> {
        match code_at("register", offset)? {
            Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::String(value))) => {
                Ok(value.to_string())
            }
            _ => Err(format!("home.register@{offset}: falta el literal").into()),
        }
    };
    let first = match code_at("SetHome", 99)? {
        Opcode::Iconst1 => 1,
        _ => return Err("home.SetHome@99: tamaño inicial incompatible".into()),
    };
    let offset = |at| -> Result<f64> {
        match code_at("GoHome", at)? {
            Opcode::Ldc2W(Loadable::LiteralConstant(LiteralConstant::Double(value))) => Ok(*value),
            _ => Err(format!("home.GoHome@{at}: desplazamiento incompatible").into()),
        }
    };
    Ok(Profile {
        literals: [literal(1)?, literal(33)?],
        first,
        offsets: [offset(322)?, offset(338)?],
    })
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    let profile = profile(bytes)?;
    let mut object = native::new_module(target)?;
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut context = object.make_context();
    context
        .func
        .signature
        .params
        .push(AbiParam::new(types::I32));
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(types::I32));
    let function = object.declare_function(FIRST, Linkage::Export, &context.func.signature)?;
    context.func.name = UserFuncName::user(0, function.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let count = b.block_params(entry)[0];
    let first = b.ins().icmp_imm_s(IntCC::Equal, count, profile.first);
    let status = b.ins().uextend(types::I32, first);
    b.ins().return_(&[status]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut context)?;

    object.clear_context(&mut context);
    context
        .func
        .signature
        .params
        .extend([types::I32, pointer, pointer, pointer].map(AbiParam::new));
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(types::I32));
    let function =
        object.declare_function(DESTINATION, Linkage::Export, &context.func.signature)?;
    context.func.name = UserFuncName::user(0, function.as_u32());
    let mut b = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = b.create_block();
    let already = b.create_block();
    let move_to = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let [same_world, current, saved, output] = b.block_params(entry) else {
        return Err("ABI incompatible para /home".into());
    };
    let (same_world, current, saved, output) = (*same_world, *current, *saved, *output);
    let mut equal = b.ins().icmp_imm_s(IntCC::NotEqual, same_world, 0);
    let coordinates = [0, 4, 8].map(|offset| {
        let a = b
            .ins()
            .load(types::I32, MemFlagsData::new(), current, offset);
        let v = b.ins().load(types::I32, MemFlagsData::new(), saved, offset);
        let same = b.ins().icmp(IntCC::Equal, a, v);
        equal = b.ins().band(equal, same);
        v
    });
    b.ins().brif(equal, already, &[], move_to, &[]);
    b.switch_to_block(already);
    let status = b.ins().iconst(types::I32, 0);
    b.ins().return_(&[status]);
    b.switch_to_block(move_to);
    for (axis, value) in coordinates.into_iter().enumerate() {
        let mut coord = b.ins().fcvt_from_sint(types::F64, value);
        if axis != 1 {
            let delta = b.ins().f64const(profile.offsets[axis / 2]);
            coord = b.ins().fadd(coord, delta);
        }
        b.ins()
            .store(MemFlagsData::new(), coord, output, [0, 8, 16][axis]);
    }
    let status = b.ins().iconst(types::I32, 1);
    b.ins().return_(&[status]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut context)?;
    Ok(object.finish().emit()?)
}
