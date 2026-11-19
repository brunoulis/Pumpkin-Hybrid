use super::opcodes;
use crate::{
    Result,
    aot::{
        bytecode, digest,
        flow::Instruction,
        integer::{LongExpression, Operand},
        native, prepare_cached,
    },
};
use cafebabe::bytecode::Opcode;
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, UserFuncName, Value, types},
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use std::{
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::Arc,
};

const ENTRY: &str = "techreborn/blockentity/cable/CableTickManager.class";
const HASH: &str = "ae10a2f4d715e43ac6b6fbc27891498df49a14b83ff5b5ece22583d3dcd9d51f";
const LIMIT: &str = "pumpkin_aot_cable_dispatch_limit";
const SHARE: &str = "pumpkin_aot_cable_buffer_share";

type DispatchLimit = unsafe extern "C" fn(i64, i64, i64, i64) -> i64;
type BufferShare = unsafe extern "C" fn(i64, i64) -> i64;

pub struct PreparedCableTick {
    limit: DispatchLimit,
    share: BufferShare,
    _library: libloading::Library,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedCableTick {
    pub fn dispatch_limit(
        &self,
        requested: i64,
        dispatched: i64,
        pending_targets: NonZeroU32,
        rate: i64,
    ) -> i64 {
        // SAFETY: emit defines the C ABI. The divisor is positive.
        unsafe {
            (self.limit)(
                requested,
                dispatched,
                i64::from(pending_targets.get()),
                rate,
            )
        }
    }

    pub fn buffer_share(&self, energy: i64, pending_cables: NonZeroU32) -> i64 {
        // SAFETY: emit defines the C ABI. The divisor is positive.
        unsafe { (self.share)(energy, i64::from(pending_cables.get())) }
    }
}

pub fn prepare_cable_tick(jar: &Path, cache: &Path) -> Result<PreparedCableTick> {
    let ((library, limit, share), module, cache_hit) = prepare_cached(
        jar,
        cache,
        concat!(
            include_str!("cable.rs"),
            include_str!("../energy.rs"),
            include_str!("../integer.rs"),
        )
        .as_bytes(),
        crate::aot::compile_only(|file| {
            let mut archive = zip::ZipArchive::new(file)?;
            let class = bytecode::read_entry(&mut archive, ENTRY, 16 * 1024)?;
            // shortcut: pin the scheduler until its Fabric transaction callbacks can be linked.
            if digest(class.as_slice())? != HASH {
                return Err(
                    format!("{ENTRY}: fuera del perfil de cables de Tech Reborn 6.2.1").into(),
                );
            }
            Ok(class)
        }),
        emit,
        |path, _| {
            let library = native::load_library(path)?;
            // SAFETY: emit declares both names and their parameter counts below.
            let limit = unsafe { *library.get::<DispatchLimit>(LIMIT.as_bytes())? };
            let share = unsafe { *library.get::<BufferShare>(SHARE.as_bytes())? };
            Ok((library, limit, share))
        },
    )?;
    Ok(PreparedCableTick {
        limit,
        share,
        _library: library,
        module,
        cache_hit,
    })
}

fn instruction_at(code: &[Instruction<'_>], offset: usize) -> Result<usize> {
    code.binary_search_by_key(&offset, |(pc, _)| *pc)
        .map_err(|_| format!("bytecode @{offset}: falta el límite del cálculo").into())
}

fn dispatch_limit(
    b: &mut FunctionBuilder<'_>,
    code: &[Instruction<'_>],
    inputs: &[Value],
) -> Result<Value> {
    use Opcode::*;
    let &[requested, dispatched, pending, rate] = inputs else {
        return Err("Firma de reparto de cable incompatible".into());
    };
    let from = instruction_at(code, 131)?;
    let getter = instruction_at(code, 143)?;
    let end = instruction_at(code, 151)?;
    let [(143, Aload(0)), (144, Invokevirtual(method)), tail @ ..] = &code[getter..end] else {
        return Err("bytecode @143: falta la consulta de tasa del cable".into());
    };
    if !bytecode::matches_member(method, "techreborn/init/TRContent$Cables", "()I")
        || method.name_and_type.name != "getTransferRate"
        || !matches!(code[end].1, Lstore(13))
    {
        return Err("bytecode @144: consulta o destino de tasa incompatible".into());
    }
    let mut expression = LongExpression::new(&[
        (2, Operand::Long(requested)),
        (6, Operand::Long(dispatched)),
        (10, Operand::WidenedPositiveInt(pending)),
    ]);
    expression.lower(b, &code[from..getter])?;
    expression.push(Operand::WidenedInt(rate));
    expression.lower(b, tail)?;
    expression.result(151)
}

fn buffer_share(
    b: &mut FunctionBuilder<'_>,
    code: &[Instruction<'_>],
    inputs: &[Value],
) -> Result<Value> {
    let &[energy, pending] = inputs else {
        return Err("Firma de búfer de cable incompatible".into());
    };
    let from = instruction_at(code, 222)?;
    let end = instruction_at(code, 227)?;
    if !matches!(&code[end].1, Opcode::Putfield(field)
        if bytecode::matches_member(field, "team/reborn/energy/api/base/SimpleSidedEnergyContainer", "J")
            && field.name_and_type.name == "amount")
    {
        return Err("bytecode @227: falta el destino del reparto de búfer".into());
    }
    let mut expression = LongExpression::new(&[
        (3, Operand::Long(energy)),
        (5, Operand::WidenedPositiveInt(pending)),
    ]);
    expression.lower(b, &code[from..end])?;
    expression.result(227)
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    let class = cafebabe::parse_class(bytes)?;
    if &*class.this_class != ENTRY.trim_end_matches(".class") {
        return Err(format!("{ENTRY}: identidad de clase incompatible").into());
    }
    let mut object = native::new_module(target)?;
    let config = object.target_config();
    for (name, params, method) in [
        (LIMIT, 4, "dispatchTransfer"),
        (SHARE, 2, "handleCableTick"),
    ] {
        let code = opcodes(&class, method)?;
        let mut ctx = object.make_context();
        ctx.func
            .signature
            .params
            .extend((0..params).map(|_| AbiParam::new(types::I64)));
        ctx.func.signature.returns.push(AbiParam::new(types::I64));
        let function = object.declare_function(name, Linkage::Export, &ctx.func.signature)?;
        ctx.func.name = UserFuncName::user(0, function.as_u32());
        let mut front = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut front);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let inputs = b.block_params(entry).to_vec();
        let result = if name == LIMIT {
            dispatch_limit(&mut b, code, &inputs)
        } else {
            buffer_share(&mut b, code, &inputs)
        }
        .map_err(|error| format!("{ENTRY}.{method}: {error}"))?;
        b.ins().return_(&[result]);
        b.seal_all_blocks();
        b.finalize(config);
        object.define_function(function, &mut ctx)?;
    }
    Ok(object.finish().emit()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, fs::File};

    #[test]
    #[ignore = "set PUMPKIN_AOT_TECH_REBORN_JAR to Tech Reborn 6.2.1"]
    fn cable_dispatch_uses_the_bytecode_arithmetic() {
        let jar = std::env::var_os("PUMPKIN_AOT_TECH_REBORN_JAR").unwrap();
        let mut archive = zip::ZipArchive::new(File::open(jar).unwrap()).unwrap();
        let mut class = bytecode::read_entry(&mut archive, ENTRY, 16 * 1024).unwrap();
        // lload_2; lload 6; lsub; lstore 11. Swap only lsub for ladd.
        let subtraction = [0x20, 0x16, 6, 0x65, 0x37, 11];
        let locations: Vec<_> = class
            .windows(subtraction.len())
            .enumerate()
            .filter_map(|(index, bytes)| (bytes == subtraction).then_some(index))
            .collect();
        let &[index] = locations.as_slice() else {
            panic!("Se esperaba una única resta de despacho: {locations:?}");
        };
        class[index + 3] = 0x61;

        let mut invalid = class.clone();
        invalid[index] = 0x21; // lload_3 points to the second slot of local 2.
        let error = emit(&invalid, native::target().unwrap()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("dispatchTransfer: bytecode @131"),
            "{error}"
        );

        let scratch = tempfile::tempdir().unwrap();
        let input = scratch.path().join("CableTickManager.class");
        fs::write(&input, &class).unwrap();
        let (library, _, _) = prepare_cached(
            &input,
            scratch.path(),
            b"cable-dispatch-arithmetic-test",
            |_, _| Ok(class),
            emit,
            |path, _| native::load_library(path),
        )
        .unwrap();
        // SAFETY: The emitter exports this symbol with the DispatchLimit ABI.
        let dispatch = unsafe { library.get::<DispatchLimit>(LIMIT.as_bytes()).unwrap() };
        assert_eq!(unsafe { dispatch(20, 6, 2, 32) }, 13);
    }
}
