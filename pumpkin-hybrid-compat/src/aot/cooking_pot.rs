use super::{bytecode, digest, native, prepare_cached};
use crate::Result;
use cafebabe::{ClassFile, bytecode::Opcode};
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, MemFlagsData, UserFuncName, condcodes::IntCC, types},
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use cranelift_object::ObjectModule;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

mod inventory;
mod recipes;
pub use inventory::PotItem;
pub use recipes::{CookingRecipe, CookingRecipes, CookingStack};

const CLASS: &str = "vectorwing/farmersdelight/common/block/entity/CookingPotBlockEntity";
const ENTRY: &str = "vectorwing/farmersdelight/common/block/entity/CookingPotBlockEntity.class";
const CLASS_HASH: &str = "95616c7f73bdf9d72a224665ca5cf4368cc8e9b0961040085cee6e544c0d41da";
const PROGRESS: &str = "pumpkin_aot_cooking_progress";
const OUTPUT: &str = "pumpkin_aot_cooking_output";

type Progress = unsafe extern "C" fn(i32, i32, i32, i32, i32, i32, *mut i32) -> i32;
type Output = unsafe extern "C" fn(i32, i32, i32) -> i32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CookingProgress {
    pub elapsed: i32,
    pub duration: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CookingUpdate {
    pub progress: CookingProgress,
    pub finish_recipe: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MealOutput {
    None,
    MoveToOutput,
    UseStoredContainer,
}

pub struct PreparedCookingPot {
    progress: Progress,
    output: Output,
    slots: [usize; 3],
    remainder_overrides: BTreeMap<String, String>,
    _library: libloading::Library,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedCookingPot {
    /// The duration is present after the engine has matched a recipe and checked `canCook`.
    pub fn progress(
        &self,
        state: CookingProgress,
        heated: bool,
        has_ingredients: bool,
        recipe_duration: Option<i32>,
    ) -> CookingUpdate {
        let mut progress = [state.elapsed, state.duration];
        // SAFETY: The function writes two signed integers and returns before the borrow ends.
        let finish = unsafe {
            (self.progress)(
                state.elapsed,
                state.duration,
                i32::from(heated),
                i32::from(has_ingredients),
                i32::from(recipe_duration.is_some()),
                recipe_duration.unwrap_or_default(),
                progress.as_mut_ptr(),
            )
        };
        let [elapsed, duration] = progress;
        CookingUpdate {
            progress: CookingProgress { elapsed, duration },
            finish_recipe: finish != 0,
        }
    }

    /// Inspect the meal after applying any recipe completion for this tick.
    pub fn meal_output(
        &self,
        has_meal: bool,
        requires_container: bool,
        has_stored_container: bool,
    ) -> MealOutput {
        // SAFETY: emit_output defines the signature with three i32 arguments and no memory access.
        match unsafe {
            (self.output)(
                i32::from(has_meal),
                i32::from(requires_container),
                i32::from(has_stored_container),
            )
        } {
            1 => MealOutput::MoveToOutput,
            2 => MealOutput::UseStoredContainer,
            _ => MealOutput::None,
        }
    }
}

pub fn prepare_cooking_pot(jar: &Path, cache: &Path) -> Result<PreparedCookingPot> {
    let ((library, progress, output, layout), module, cache_hit) = prepare_cached(
        jar,
        cache,
        include_bytes!("cooking_pot.rs"),
        |file| {
            let mut archive = zip::ZipArchive::new(file)?;
            let bytes = bytecode::read_entry(&mut archive, ENTRY, 128 * 1024)?;
            // shortcut: pin the class while world queries and Java objects are supplied by the host.
            if digest(bytes.as_slice())? != CLASS_HASH {
                return Err(format!(
                    "{ENTRY}: fuera del perfil Farmer’s Delight Refabricated 26.3-3.6.30"
                )
                .into());
            }
            Ok(bytes)
        },
        emit,
        |path, class| {
            let library = native::load_library(path)?;
            // SAFETY: Both export signatures are defined by this module's emitters.
            let (progress, output) = unsafe {
                (
                    *library.get::<Progress>(PROGRESS.as_bytes())?,
                    *library.get::<Output>(OUTPUT.as_bytes())?,
                )
            };
            Ok((library, progress, output, lower(class)?))
        },
    )?;
    Ok(PreparedCookingPot {
        progress,
        output,
        slots: layout.slots.map(usize::from),
        remainder_overrides: layout.remainder_overrides,
        _library: library,
        module,
        cache_hit,
    })
}

fn instructions<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    name: &str,
    descriptor: &str,
) -> Result<&'a [(usize, Opcode<'bytes>)]> {
    let method = class
        .methods
        .iter()
        .find(|method| method.name == name && method.descriptor.to_string() == descriptor)
        .ok_or_else(|| format!("{CLASS}: falta {name}{descriptor}"))?;
    let body = bytecode::code_body(method)?;
    Ok(&body
        .bytecode
        .as_ref()
        .ok_or_else(|| format!("{CLASS}.{name}: falta el bytecode"))?
        .opcodes)
}

fn at<'a, 'bytes>(
    code: &'a [(usize, Opcode<'bytes>)],
    offset: usize,
) -> Option<&'a Opcode<'bytes>> {
    code.iter()
        .find_map(|(at, op)| (*at == offset).then_some(op))
}

struct CookingConstants {
    increase: i64,
    decrease: i64,
    minimum: i64,
    reset: i64,
    slots: [u8; 3],
    remainder_overrides: BTreeMap<String, String>,
}

fn lower(bytes: &[u8]) -> Result<CookingConstants> {
    use Opcode::*;
    let class = cafebabe::parse_class(bytes)?;
    let tick = instructions(
        &class,
        "cookingTick",
        "(Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;Lvectorwing/farmersdelight/common/block/entity/CookingPotBlockEntity;)V",
    )?;
    let cook = instructions(
        &class,
        "processCooking",
        "(Lnet/minecraft/world/item/crafting/RecipeHolder;Lvectorwing/farmersdelight/common/block/entity/CookingPotBlockEntity;)Z",
    )?;

    let value = |code, method, offset| -> Result<i64> {
        Ok(match at(code, offset) {
            Some(Iconst0) => 0,
            Some(Iconst1) => 1,
            Some(Iconst2) => 2,
            Some(Bipush(value)) => i64::from(*value),
            _ => return Err(format!("{CLASS}.{method}@{offset}: constante incompatible").into()),
        })
    };
    let decrease = value(tick, "cookingTick", 93)?;
    let minimum = value(tick, "cookingTick", 95)?;
    if !matches!(at(tick, 94), Some(Isub))
        || !matches!(at(tick, 122), Some(Isub))
        || value(tick, "cookingTick", 121)? != decrease
        || value(tick, "cookingTick", 123)? != minimum
    {
        return Err(format!("{CLASS}.cookingTick@93: enfriamiento incompatible").into());
    }
    for offset in [100, 128] {
        if !matches!(at(tick, offset), Some(Invokestatic(member))
            if bytecode::matches_member(member, "net/minecraft/util/Mth", "(III)I")
            && member.name_and_type.name == "clamp")
        {
            return Err(
                format!("{CLASS}.cookingTick@{offset}: se esperaba Mth.clamp(III)I").into(),
            );
        }
    }
    if !matches!(at(cook, 6), Some(Iadd)) || !matches!(at(cook, 32), Some(IfIcmpge(5))) {
        return Err(format!("{CLASS}.processCooking@32: umbral incompatible").into());
    }
    if !matches!(at(tick, 145), Some(Ifne(44)))
        || !matches!(at(tick, 154), Some(Ifne(13)))
        || !matches!(at(tick, 179), Some(Ifne(10)))
    {
        return Err(format!("{CLASS}.cookingTick@145: selección de salida incompatible").into());
    }
    for (offset, name) in [
        (158, "moveMealToOutput"),
        (183, "useStoredContainersOnMeal"),
    ] {
        if !matches!(at(tick, offset), Some(Invokevirtual(member))
            if bytecode::matches_member(member, CLASS, "()V") && member.name_and_type.name == name)
        {
            return Err(format!("{CLASS}.cookingTick@{offset}: se esperaba {name}()V").into());
        }
    }
    let store = instructions(&class, "useStoredContainersOnMeal", "()V")?;
    let slot = |offset| -> Result<u8> {
        match at(store, offset) {
            Some(Bipush(index @ 6..=8)) => Ok(*index as u8),
            _ => Err(
                format!("{CLASS}.useStoredContainersOnMeal@{offset}: ranura incompatible").into(),
            ),
        }
    };
    Ok(CookingConstants {
        increase: value(cook, "processCooking", 5)?,
        decrease,
        minimum,
        reset: value(cook, "processCooking", 38)?,
        slots: [slot(4)?, slot(14)?, slot(24)?],
        remainder_overrides: remainder_overrides(&class)?,
    })
}

fn remainder_overrides(class: &ClassFile<'_>) -> Result<BTreeMap<String, String>> {
    use Opcode::*;
    let code = instructions(class, "<clinit>", "()V")?;
    let shape = || format!("{CLASS}.<clinit>@18: mapa de recipientes incompatible");
    let Some(Bipush(count @ 1..=32)) = at(code, 18) else {
        return Err(shape().into());
    };
    let start = code
        .binary_search_by_key(&23, |step| step.0)
        .map_err(|_| shape())?;
    let end = code
        .binary_search_by_key(&199, |step| step.0)
        .map_err(|_| shape())?;
    let entries = &code[start..end];
    if entries.len() != *count as usize * 6 {
        return Err(shape().into());
    }
    let mut overrides = BTreeMap::new();
    for entry in entries.as_chunks::<6>().0 {
        let [
            (_, Dup),
            _,
            (_, Getstatic(key)),
            (_, Getstatic(value)),
            (_, Invokestatic(call)),
            (_, Aastore),
        ] = entry
        else {
            return Err(format!(
                "{CLASS}.<clinit>@{}: entrada del mapa incompatible",
                entry[0].0
            )
            .into());
        };
        let item = |member: &cafebabe::constant_pool::MemberRef<'_>| {
            bytecode::matches_member(
                member,
                "net/minecraft/world/item/Items",
                "Lnet/minecraft/world/item/Item;",
            )
            .then(|| {
                format!(
                    "minecraft:{}",
                    member.name_and_type.name.to_ascii_lowercase()
                )
            })
        };
        if !bytecode::matches_member(
            call,
            "java/util/Map",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map$Entry;",
        ) || call.name_and_type.name != "entry"
        {
            return Err(shape().into());
        }
        if overrides
            .insert(item(key).ok_or_else(shape)?, item(value).ok_or_else(shape)?)
            .is_some()
        {
            return Err(shape().into());
        }
    }
    Ok(overrides)
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    let constants = lower(bytes)?;
    let mut object = native::new_module(target)?;
    emit_progress(&mut object, constants)?;
    emit_output(&mut object)?;
    Ok(object.finish().emit()?)
}

fn emit_progress(object: &mut ObjectModule, constants: CookingConstants) -> Result<()> {
    let config = object.target_config();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([types::I32; 6].map(AbiParam::new));
    ctx.func
        .signature
        .params
        .push(AbiParam::new(config.pointer_type()));
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let function = object.declare_function(PROGRESS, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, function.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut front);
    let entry = b.create_block();
    let advance = b.create_block();
    let idle = b.create_block();
    let cool = b.create_block();
    let output = b.create_block();
    b.append_block_params_for_function_params(entry);
    for ty in [types::I32; 3] {
        b.append_block_param(output, ty);
    }
    b.switch_to_block(entry);
    let &[elapsed, duration, heated, input, matched, recipe, out] = b.block_params(entry) else {
        unreachable!()
    };
    let burning = b.ins().band(heated, input);
    let can_cook = b.ins().band(burning, matched);
    let zero = b.ins().iconst(types::I32, 0);
    b.ins().brif(can_cook, advance, &[], idle, &[]);

    b.switch_to_block(advance);
    let next = b.ins().iadd_imm_s(elapsed, constants.increase);
    let complete = b.ins().icmp(IntCC::SignedGreaterThanOrEqual, next, recipe);
    let reset = b.ins().iconst(types::I32, constants.reset);
    let next = b.ins().select(complete, reset, next);
    let finish_recipe = b.ins().uextend(types::I32, complete);
    b.ins()
        .jump(output, &[next.into(), recipe.into(), finish_recipe.into()]);

    b.switch_to_block(idle);
    let positive = b.ins().icmp_imm_s(IntCC::SignedGreaterThan, elapsed, 0);
    let positive = b.ins().uextend(types::I32, positive);
    let should_cool = b.ins().bor(burning, positive);
    b.ins().brif(
        should_cool,
        cool,
        &[],
        output,
        &[elapsed.into(), duration.into(), zero.into()],
    );

    b.switch_to_block(cool);
    let next = b.ins().iadd_imm_s(elapsed, -constants.decrease);
    let floor = b.ins().iconst(types::I32, constants.minimum);
    let next = b.ins().smax(next, floor);
    let next = b.ins().smin(next, duration);
    b.ins()
        .jump(output, &[next.into(), duration.into(), zero.into()]);

    b.switch_to_block(output);
    let &[elapsed, duration, finish_recipe] = b.block_params(output) else {
        unreachable!()
    };
    b.ins().store(MemFlagsData::new(), elapsed, out, 0);
    b.ins().store(MemFlagsData::new(), duration, out, 4);
    b.ins().return_(&[finish_recipe]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut ctx)?;
    Ok(())
}

fn emit_output(object: &mut ObjectModule) -> Result<()> {
    let config = object.target_config();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([types::I32; 3].map(AbiParam::new));
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let function = object.declare_function(OUTPUT, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, function.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut front);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let &[meal, requires_container, stored_container] = b.block_params(entry) else {
        unreachable!()
    };
    let none = b.ins().iconst(types::I32, 0);
    let move_to_output = b.ins().iconst(types::I32, 1);
    let use_container = b.ins().iconst(types::I32, 2);
    let plate = b.ins().select(stored_container, use_container, none);
    let action = b.ins().select(requires_container, plate, move_to_output);
    let action = b.ins().select(meal, action, none);
    b.ins().return_(&[action]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut ctx)?;
    Ok(())
}
