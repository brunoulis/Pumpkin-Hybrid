use super::opcodes;
use crate::{
    Result,
    aot::{bytecode, digest, native, prepare_cached},
};
use cafebabe::bytecode::Opcode;
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, UserFuncName, types},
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
        concat!(include_str!("cable.rs"), include_str!("../energy.rs")).as_bytes(),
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

fn validate_arithmetic(bytes: &[u8]) -> Result<()> {
    use Opcode::*;
    let class = cafebabe::parse_class(bytes)?;
    let code = opcodes(&class, "dispatchTransfer")?;
    let allocation = code.iter().position(|(pc, _)| *pc == 131);
    if !allocation.is_some_and(|start| {
        matches!(
            &code[start..],
            [
                (131, Lload(2)),
                (132, Lload(6)),
                (134, Lsub),
                (135, Lstore(11)),
                (137, Lload(11)),
                (139, Iload(10)),
                (141, I2l),
                (142, Ldiv),
                (143, Aload(0)),
                (144, Invokevirtual(rate)),
                (147, I2l),
                (148, Invokestatic(minimum)),
                ..
            ]
            if bytecode::matches_member(rate, "techreborn/init/TRContent$Cables", "()I")
                && rate.name_and_type.name == "getTransferRate"
                && bytecode::matches_member(minimum, "java/lang/Math", "(JJ)J")
                && minimum.name_and_type.name == "min"
        )
    }) {
        return Err(format!("{ENTRY}.dispatchTransfer@131: reparto incompatible").into());
    }
    let code = opcodes(&class, "handleCableTick")?;
    let split = code.iter().position(|(pc, _)| *pc == 222);
    if !split.is_some_and(|start| {
        matches!(
            &code[start..],
            [(222, Lload(3)), (223, Iload(5)), (225, I2l), (226, Ldiv), (227, Putfield(amount)), ..]
            if bytecode::matches_member(amount, "team/reborn/energy/api/base/SimpleSidedEnergyContainer", "J")
                && amount.name_and_type.name == "amount"
        )
    }) {
        return Err(format!("{ENTRY}.handleCableTick@222: reparto de búfer incompatible").into());
    }
    Ok(())
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    validate_arithmetic(bytes)?;
    let mut object = native::new_module(target)?;
    let config = object.target_config();
    for (name, params) in [(LIMIT, 4), (SHARE, 2)] {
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
        let result = match *b.block_params(entry) {
            [requested, dispatched, pending, rate] => {
                let remaining = b.ins().isub(requested, dispatched);
                let share = b.ins().sdiv(remaining, pending);
                b.ins().smin(share, rate)
            }
            [energy, pending] => b.ins().sdiv(energy, pending),
            _ => unreachable!(),
        };
        b.ins().return_(&[result]);
        b.seal_all_blocks();
        b.finalize(config);
        object.define_function(function, &mut ctx)?;
    }
    Ok(object.finish().emit()?)
}
