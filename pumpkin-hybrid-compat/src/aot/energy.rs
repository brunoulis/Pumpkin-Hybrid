use super::{bytecode, digest, native, prepare_cached};
use crate::Result;
use cafebabe::{ClassFile, attributes::AttributeData, bytecode::Opcode};
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, UserFuncName, types},
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) mod cable;

const EMBEDDED_JAR: &str = "META-INF/jars/energy-5.0.0.jar";
const EMBEDDED_HASH: &str = "889afc438d3e4add5cfdac76517da7987a2c495e4731690a56f2c5dee775db59";
const MOVE_ENTRY: &str = "team/reborn/energy/api/EnergyStorageUtil.class";
const STORAGE_ENTRY: &str =
    "team/reborn/energy/api/base/SimpleSidedEnergyContainer$SideStorage.class";
const ITEM_STORAGE_ENTRY: &str = "team/reborn/energy/impl/SimpleItemEnergyStorageImpl.class";
const SYMBOL: &str = "pumpkin_aot_energy_transfer_amount";
type TransferAmount = unsafe extern "C" fn(i64, i64, i64, i64, i64) -> i64;

pub struct PreparedEnergyTransfer {
    amount: TransferAmount,
    _library: libloading::Library,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedEnergyTransfer {
    /// Computes the move between two sided containers under the host's write locks.
    /// The host commits the same amount to both containers after this call.
    pub fn amount(&self, available: i64, output: i64, space: i64, input: i64, limit: i64) -> i64 {
        // SAFETY: The emitter exports a pure i64 calculation with the C ABI above.
        unsafe { (self.amount)(available, output, space, input, limit) }
    }
}

pub fn prepare_energy_transfer(jar: &Path, cache: &Path) -> Result<PreparedEnergyTransfer> {
    let ((library, amount), module, cache_hit) = prepare_cached(
        jar,
        cache,
        include_bytes!("energy.rs"),
        super::compile_only(|file| {
            let mut archive = zip::ZipArchive::new(file)?;
            let energy = bytecode::read_entry(&mut archive, EMBEDDED_JAR, 1024 * 1024)?;
            // shortcut: only the pinned Team Reborn Energy API is lowered for this host contract.
            if digest(energy.as_slice())? != EMBEDDED_HASH {
                return Err(format!("{EMBEDDED_JAR}: fuera del perfil de energía 5.0.0").into());
            }
            Ok(energy)
        }),
        emit,
        |path, _| {
            let library = native::load_library(path)?;
            // SAFETY: emit defines this symbol with the matching C ABI.
            let amount = unsafe { *library.get::<TransferAmount>(SYMBOL.as_bytes())? };
            Ok((library, amount))
        },
    )?;
    Ok(PreparedEnergyTransfer {
        amount,
        _library: library,
        module,
        cache_hit,
    })
}

fn opcodes<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    name: &str,
) -> Result<&'a [(usize, Opcode<'bytes>)]> {
    let method = class
        .methods
        .iter()
        .find(|method| method.name == name)
        .ok_or_else(|| format!("{}: falta {name}", class.this_class))?;
    // The pinned energy methods can have transaction cleanup handlers outside
    // the checked instructions. Those handlers stay on the host side.
    let body = method
        .attributes
        .iter()
        .find_map(|attribute| match &attribute.data {
            AttributeData::Code(code) => Some(code),
            _ => None,
        })
        .ok_or("Falta el cuerpo del método de energía")?;
    Ok(&body
        .bytecode
        .as_ref()
        .ok_or("Falta el bytecode de energía")?
        .opcodes)
}

fn validate_bytecode(bytes: &[u8]) -> Result<()> {
    use Opcode::*;
    let mut jar = zip::ZipArchive::new(Cursor::new(bytes))?;
    let movement = bytecode::read_entry(&mut jar, MOVE_ENTRY, 16 * 1024)?;
    let storage = bytecode::read_entry(&mut jar, STORAGE_ENTRY, 16 * 1024)?;
    let item_storage = bytecode::read_entry(&mut jar, ITEM_STORAGE_ENTRY, 16 * 1024)?;
    let item_storage = cafebabe::parse_class(&item_storage)?;
    let movement = cafebabe::parse_class(&movement)?;
    let storage = cafebabe::parse_class(&storage)?;
    let tick = opcodes(&movement, "move")?;
    for (offset, name) in [
        (25, "extract"),
        (88, "insert"),
        (100, "extract"),
        (113, "commit"),
    ] {
        if !tick.iter().any(|(pc, opcode)| {
            *pc == offset
                && matches!(opcode, Invokeinterface(member, _) if member.name_and_type.name == name)
        }) {
            return Err(format!("{MOVE_ENTRY}.move@{offset}: se esperaba {name}").into());
        }
    }
    if !tick
        .iter()
        .any(|(pc, opcode)| *pc == 108 && matches!(opcode, Ifne(29)))
    {
        return Err(format!("{MOVE_ENTRY}.move@108: falta la comprobación de extracción").into());
    }

    for (class, entry, method, minima, (gate, jump)) in [
        (&storage, STORAGE_ENTRY, "extract", [23, 26], (35, 28)),
        (&storage, STORAGE_ENTRY, "insert", [28, 31], (40, 28)),
        (
            &item_storage,
            ITEM_STORAGE_ENTRY,
            "insert",
            [39, 42],
            (51, 24),
        ),
    ] {
        let instructions = opcodes(class, method)?;
        for offset in minima {
            if !instructions.iter().any(|(pc, opcode)| *pc == offset
                && matches!(opcode, Invokestatic(member) if bytecode::matches_member(member, "java/lang/Math", "(JJ)J")
                    && member.name_and_type.name == "min"))
            {
                return Err(format!("{entry}.{method}@{offset}: se esperaba Math.min(JJ)J").into());
            }
        }
        if !instructions
            .iter()
            .any(|(pc, opcode)| *pc == gate && matches!(opcode, Ifle(offset) if *offset == jump))
        {
            return Err(format!(
                "{entry}.{method}@{gate}: falta la comprobación del importe positivo"
            )
            .into());
        }
    }
    Ok(())
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    validate_bytecode(bytes)?;
    let mut object = native::new_module(target)?;
    let config = object.target_config();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([types::I64; 5].map(AbiParam::new));
    ctx.func.signature.returns.push(AbiParam::new(types::I64));
    let function = object.declare_function(SYMBOL, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, function.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut front);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let &[available, output, space, input, limit] = b.block_params(entry) else {
        unreachable!()
    };

    // SideStorage bounds extraction by its amount and side limit. The nested
    // transaction then bounds insertion and re-extracts just what was inserted.
    let extracted = b.ins().smin(available, output);
    let extracted = b.ins().smin(extracted, limit);
    let accepted = b.ins().smin(space, input);
    let accepted = b.ins().smin(accepted, extracted);
    let zero = b.ins().iconst(types::I64, 0);
    let moved = b.ins().smax(accepted, zero);
    b.ins().return_(&[moved]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut ctx)?;
    Ok(object.finish().emit()?)
}

#[cfg(test)]
mod tests {
    use super::prepare_energy_transfer;
    use std::path::PathBuf;

    #[test]
    #[ignore = "set PUMPKIN_AOT_TECH_REBORN_JAR to Tech Reborn 6.2.1"]
    fn energy_transfer_matches_sided_storage_limits() {
        let jar = PathBuf::from(std::env::var_os("PUMPKIN_AOT_TECH_REBORN_JAR").unwrap());
        let cache = tempfile::tempdir().unwrap();
        let transfer = prepare_energy_transfer(&jar, cache.path()).unwrap();
        assert!(!transfer.cache_hit);
        for (available, output, space, input, limit, accepted) in [
            (10, 32, 3, 32, i64::MAX, 3),
            (10, 32, 40_000, 0, i64::MAX, 0),
            (80, 32, 40_000, 32, i64::MAX, 32),
            (32, 32, 0, 32, i64::MAX, 0),
            (0, 32, 40_000, 32, i64::MAX, 0),
            (80, 128, 40_000, 32, i64::MAX, 32),
            (80, 128, 40_000, 32, 8, 8),
        ] {
            assert_eq!(
                transfer.amount(available, output, space, input, limit),
                accepted
            );
        }
        let warm = prepare_energy_transfer(&jar, cache.path()).unwrap();
        assert!(warm.cache_hit);
        assert_eq!(warm.module, transfer.module);
    }
}
