use super::{bytecode, digest, native, prepare_cached};
use crate::Result;
use cafebabe::bytecode::Opcode;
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

mod nbt;
mod redstone;
mod transfer;
pub use nbt::GeneratorFuel;
pub use redstone::RebornPowerMode;
pub use transfer::TransferSlot;

const CLASS: &str = "techreborn/blockentity/generator/basic/SolidFuelGeneratorBlockEntity";
const ENTRY: &str = "techreborn/blockentity/generator/basic/SolidFuelGeneratorBlockEntity.class";
const HASH: &str = "a0bf856fc29f68f057fd8bc2f8c32cd56b256b1462b96966f6d03e65c5f037b9";
const SYMBOL: &str = "pumpkin_aot_solid_fuel_tick";
const TICK: &str = "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;Lreborncore/common/blockentity/MachineBaseBlockEntity;)V";

type Tick = unsafe extern "C" fn(i32, i32, i64, i32, i32, *mut i32) -> i32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeneratorTick {
    pub burn_time: i32,
    pub total_burn_time: i32,
    pub produced: i32,
    pub consume_fuel: bool,
    pub active: Option<bool>,
}

pub struct PreparedSolidFuel {
    tick: Tick,
    shift: transfer::Transfer,
    power_active: redstone::Active,
    _library: libloading::Library,
    fuel_divisor: i32,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedSolidFuel {
    pub fn power_active(&self, mode: RebornPowerMode, powered: bool) -> bool {
        // SAFETY: emit defines a pure predicate with this C ABI.
        unsafe { (self.power_active)(mode as i32, i32::from(powered)) != 0 }
    }

    /// Fills each destination's moved count and returns the untouched part of the source.
    pub fn shift_stack(&self, count: u8, capacity: u8, slots: &mut [TransferSlot]) -> u8 {
        for slot in slots.iter_mut() {
            slot.moved = 0;
        }
        // SAFETY: emit reads and writes exactly this slice, with no callbacks.
        unsafe {
            (self.shift)(
                i32::from(count),
                i32::from(capacity),
                slots.as_mut_ptr(),
                slots.len(),
            ) as u8
        }
    }

    /// Advances the generator after discharge. The host resolves fuel duration and capacity.
    /// The caller applies the result and handles inventory remainders and neighbor transfers.
    pub fn tick(
        &self,
        burn_time: i32,
        total_burn_time: i32,
        free_space: i64,
        generation: i32,
        fuel_time: i32,
    ) -> GeneratorTick {
        let mut output = [0; 4];
        // SAFETY: The generated symbol writes four i32s synchronously to the provided buffer.
        let consume_fuel = unsafe {
            (self.tick)(
                burn_time,
                total_burn_time,
                free_space,
                generation,
                fuel_time,
                output.as_mut_ptr(),
            )
        } != 0;
        let [burn_time, total_burn_time, produced, active] = output;
        GeneratorTick {
            burn_time,
            total_burn_time,
            produced,
            consume_fuel,
            active: (active >= 0).then_some(active != 0),
        }
    }
}

pub fn prepare_solid_fuel(jar: &Path, cache: &Path) -> Result<PreparedSolidFuel> {
    let reborn_classes = std::cell::Cell::new(None);
    let ((library, tick, native_shift, power_active, fuel_divisor), module, cache_hit) =
        prepare_cached(
            jar,
            cache,
            concat!(
                include_str!("solid_fuel.rs"),
                include_str!("solid_fuel/transfer.rs"),
                include_str!("solid_fuel/redstone.rs")
            )
            .as_bytes(),
            |file, cache_hit| {
                let mut archive = zip::ZipArchive::new(file)?;
                let class = bytecode::read_entry(&mut archive, ENTRY, 128 * 1024)?;
                // shortcut: target the original class while Java object and energy APIs are host contracts.
                if digest(class.as_slice())? != HASH {
                    return Err(format!("{ENTRY}: fuera del perfil Tech Reborn 6.2.1").into());
                }
                if cache_hit {
                    return Ok(class);
                }
                let nested = "META-INF/jars/RebornCore-6.2.1.jar";
                let reborn = bytecode::read_entry(&mut archive, nested, 4 * 1024 * 1024)?;
                if digest(reborn.as_slice())?
                    != "f2fc8ff95fb931a9dc2f52b5c43456e59e030d4f152133b940722b34776f0198"
                {
                    return Err(format!("{nested}: fuera del perfil RebornCore 6.2.1").into());
                }
                let mut reborn = zip::ZipArchive::new(std::io::Cursor::new(reborn))?;
                reborn_classes.set(Some([
                    bytecode::read_entry(&mut reborn, transfer::ENTRY, 128 * 1024)?,
                    bytecode::read_entry(&mut reborn, redstone::ENTRY, 64 * 1024)?,
                ]));
                Ok(class)
            },
            |class, target| {
                emit(
                    class,
                    target,
                    &reborn_classes
                        .take()
                        .ok_or("Faltan las clases de RebornCore")?,
                )
            },
            |path, class| {
                let library = native::load_library(path)?;
                // SAFETY: emit defines this exported symbol and its C ABI.
                let tick = unsafe { *library.get::<Tick>(SYMBOL.as_bytes())? };
                let native_shift =
                    unsafe { *library.get::<transfer::Transfer>(transfer::SYMBOL.as_bytes())? };
                let power_active =
                    unsafe { *library.get::<redstone::Active>(redstone::SYMBOL.as_bytes())? };
                Ok((
                    library,
                    tick,
                    native_shift,
                    power_active,
                    fuel_divisor(class)?,
                ))
            },
        )?;
    Ok(PreparedSolidFuel {
        tick,
        shift: native_shift,
        power_active,
        _library: library,
        fuel_divisor,
        module,
        cache_hit,
    })
}

fn fuel_divisor(class_bytes: &[u8]) -> Result<i32> {
    use Opcode::*;
    let class = cafebabe::parse_class(class_bytes)?;
    let method = class
        .methods
        .iter()
        .find(|method| method.name == "getItemBurnTime")
        .ok_or("Tech Reborn: falta getItemBurnTime")?;
    let body = bytecode::code_body(method)?;
    let code = &body
        .bytecode
        .as_ref()
        .ok_or("Tech Reborn: falta el bytecode del combustible")?
        .opcodes;
    match code.as_slice() {
        [.., (15, Iconst4), (16, Idiv), (17, Ireturn)] => Ok(4),
        _ => Err(format!("{CLASS}.getItemBurnTime@15: divisor incompatible").into()),
    }
}

fn lower(class_bytes: &[u8]) -> Result<i64> {
    use Opcode::*;
    let class = cafebabe::parse_class(class_bytes)?;
    let method = class
        .methods
        .iter()
        .find(|method| method.name == "tick" && method.descriptor.to_string() == TICK)
        .ok_or_else(|| format!("{CLASS}: falta tick{TICK}"))?;
    let code = bytecode::code_body(method)?;
    let code = &code
        .bytecode
        .as_ref()
        .ok_or("Tech Reborn tick: falta el bytecode")?
        .opcodes;
    let at = |offset| {
        code.iter()
            .find(|(pc, _)| *pc == offset)
            .map(|(_, opcode)| opcode)
    };
    for (offset, matches) in [
        (51, matches!(at(51), Some(Iflt(47)))),
        (58, matches!(at(58), Some(Ifle(49)))),
        (67, matches!(at(67), Some(Isub))),
        (111, matches!(at(111), Some(Ifne(150)))),
        (148, matches!(at(148), Some(Ifle(113)))),
        (130, matches!(at(130), Some(Iconst0))),
        (256, matches!(at(256), Some(Iconst1))),
        (
            87,
            matches!(at(87), Some(Invokevirtual(method)) if method.name_and_type.name == "addEnergy"),
        ),
        (
            134,
            matches!(at(134), Some(Invokestatic(method)) if method.name_and_type.name == "getItemBurnTime"),
        ),
        (
            257,
            matches!(at(257), Some(Invokevirtual(method)) if method.name_and_type.name == "shrinkSlot"),
        ),
    ] {
        if !matches {
            return Err(
                format!("{CLASS}.tick@{offset}: bytecode de generación incompatible").into(),
            );
        }
    }
    match at(66) {
        Some(Iconst1) => Ok(1),
        Some(Bipush(value)) => Ok(i64::from(*value)),
        _ => Err(format!("{CLASS}.tick@66: falta el decremento de combustión").into()),
    }
}

fn emit(
    bytes: &[u8],
    target: Arc<dyn TargetIsa>,
    [shift, power]: &[Vec<u8>; 2],
) -> Result<Vec<u8>> {
    let decrement = lower(bytes)?;
    let mut object = native::new_module(target)?;
    let config = object.target_config();
    let mut ctx = object.make_context();
    ctx.func.signature.params.extend(
        [
            types::I32,
            types::I32,
            types::I64,
            types::I32,
            types::I32,
            config.pointer_type(),
        ]
        .map(AbiParam::new),
    );
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let function = object.declare_function(SYMBOL, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, function.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut ctx.func, &mut front);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let &[burn, total, free, generation, fuel, out] = builder.block_params(entry) else {
        unreachable!()
    };
    let generation_long = builder.ins().sextend(types::I64, generation);
    let room = builder
        .ins()
        .icmp(IntCC::SignedGreaterThanOrEqual, free, generation_long);
    let burning = builder.ins().icmp_imm_s(IntCC::SignedGreaterThan, burn, 0);
    let produce = builder.ins().band(room, burning);
    let remaining = builder.ins().iadd_imm_s(burn, -decrement);
    let remaining = builder.ins().select(produce, remaining, burn);
    let zero = builder.ins().iconst(types::I32, 0);
    let produced = builder.ins().select(produce, generation, zero);

    let refuel = builder.ins().icmp_imm_s(IntCC::Equal, remaining, 0);
    let next_burn = builder.ins().select(refuel, fuel, remaining);
    let next_total = builder.ins().select(refuel, fuel, total);
    let fuel_valid = builder.ins().icmp_imm_s(IntCC::SignedGreaterThan, fuel, 0);
    let consumed = builder.ins().band(refuel, fuel_valid);
    let consumed = builder.ins().uextend(types::I32, consumed);
    // The original tick calls updateState when blocked or checking for new fuel.
    let blocked = builder.ins().icmp_imm_s(IntCC::Equal, room, 0);
    let update_active = builder.ins().bor(blocked, refuel);
    let produced_long = builder.ins().sextend(types::I64, produced);
    let free_after = builder.ins().isub(free, produced_long);
    let has_space = builder
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThan, free_after, 0);
    let has_fuel = builder
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThan, next_burn, 0);
    let active = builder.ins().band(has_space, has_fuel);
    let active = builder.ins().uextend(types::I32, active);
    let unchanged = builder.ins().iconst(types::I32, -1);
    let active = builder.ins().select(update_active, active, unchanged);

    builder.ins().store(MemFlagsData::new(), next_burn, out, 0);
    builder.ins().store(MemFlagsData::new(), next_total, out, 4);
    builder.ins().store(MemFlagsData::new(), produced, out, 8);
    builder.ins().store(MemFlagsData::new(), active, out, 12);
    builder.ins().return_(&[consumed]);
    builder.seal_all_blocks();
    builder.finalize(config);
    object.define_function(function, &mut ctx)?;
    transfer::emit(&mut object, shift)?;
    redstone::emit(&mut object, power)?;
    Ok(object.finish().emit()?)
}

#[cfg(test)]
mod tests {
    use super::{GeneratorTick, prepare_solid_fuel};
    use std::path::PathBuf;

    #[test]
    #[ignore = "set PUMPKIN_AOT_TECH_REBORN_JAR to Tech Reborn 6.2.1"]
    fn isolated_generator_matches_fabric_ticks() {
        let jar = PathBuf::from(std::env::var_os("PUMPKIN_AOT_TECH_REBORN_JAR").unwrap());
        let cache = tempfile::tempdir().unwrap();
        let generator = prepare_solid_fuel(&jar, cache.path()).unwrap();
        assert!(!generator.cache_hit);
        let cases = [
            // burn, total, energy, next fuel, next burn, next total, energy delta, consumes fuel
            (0, 0, 0, 400, 400, 400, 0, true, Some(true)),
            (400, 400, 0, 0, 399, 400, 10, false, None),
            (399, 400, 10, 0, 398, 400, 10, false, None),
            (2, 1600, 9995, 0, 2, 1600, 0, false, Some(true)),
            (0, 0, 0, 0, 0, 0, 0, false, Some(false)),
            (1, 400, 9990, 0, 0, 0, 10, false, Some(false)),
            (1, 400, 9990, 400, 400, 400, 10, true, Some(false)),
            (0, 0, 10000, 400, 400, 400, 0, true, Some(false)),
            (-1, 400, 40, 400, -1, 400, 0, false, None),
        ];
        let warm = prepare_solid_fuel(&jar, cache.path()).unwrap();
        assert!(warm.cache_hit);
        assert_eq!(warm.module, generator.module);
        for (burn, total, energy, fuel, next, next_total, produced, consumed, active) in cases {
            let want = GeneratorTick {
                burn_time: next,
                total_burn_time: next_total,
                produced,
                consume_fuel: consumed,
                active,
            };
            assert_eq!(generator.tick(burn, total, 10000 - energy, 10, fuel), want);
            assert_eq!(warm.tick(burn, total, 10000 - energy, 10, fuel), want);
        }
    }
}
#[test]
#[ignore = "set PUMPKIN_AOT_TECH_REBORN_JAR to Tech Reborn 6.2.1"]
fn reborn_power_mode_matches_the_original_redstone_truth_table() {
    let jar = PathBuf::from(std::env::var_os("PUMPKIN_AOT_TECH_REBORN_JAR").unwrap());
    let cache = tempfile::tempdir().unwrap();
    let module = prepare_solid_fuel(&jar, cache.path()).unwrap();
    for (mode, outputs) in [
        (RebornPowerMode::Ignored, [true, true]),
        (RebornPowerMode::EnabledOn, [false, true]),
        (RebornPowerMode::EnabledOff, [true, false]),
    ] {
        assert_eq!(
            [false, true].map(|powered| module.power_active(mode, powered)),
            outputs
        );
    }
}

#[test]
#[ignore = "set PUMPKIN_AOT_TECH_REBORN_JAR to Tech Reborn 6.2.1"]
fn shift_stack_merges_before_filling_and_respects_slot_limits() {
    use super::{TransferSlot, prepare_solid_fuel};
    let jar = std::path::PathBuf::from(std::env::var_os("PUMPKIN_AOT_TECH_REBORN_JAR").unwrap());
    let cache = tempfile::tempdir().unwrap();
    let native = prepare_solid_fuel(&jar, cache.path()).unwrap();
    let mut slots = [
        TransferSlot::new(0, 64, true),
        TransferSlot::new(60, 64, true),
        TransferSlot::new(63, 64, false),
    ];
    assert_eq!(native.shift_stack(6, 64, &mut slots), 0);
    assert_eq!(slots.map(|slot| slot.moved()), [2, 4, 0]);
    assert_eq!(native.shift_stack(2, 64, &mut slots), 0);
    assert_eq!(slots.map(|slot| slot.moved()), [0, 2, 0]);
    let warm = prepare_solid_fuel(&jar, cache.path()).unwrap();
    assert!(warm.cache_hit);
    let mut slots = [
        TransferSlot::new(9, 64, true),
        TransferSlot::new(0, 64, false),
    ];
    assert_eq!(warm.shift_stack(10, 10, &mut slots), 9);
    assert_eq!(slots.map(|slot| slot.moved()), [1, 0]);
    assert_eq!(warm.shift_stack(7, 64, &mut []), 7);
}
