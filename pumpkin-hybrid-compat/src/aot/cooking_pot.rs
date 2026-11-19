use super::{bytecode, digest, native, prepare_cached};
use crate::Result;
use cafebabe::{ClassFile, bytecode::Opcode};
use cranelift_codegen::{
    ir::{
        AbiParam, InstBuilder, MemFlagsData, UserFuncName,
        condcodes::{FloatCC, IntCC},
        types,
    },
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use cranelift_object::ObjectModule;
use std::{
    cell::Cell,
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

mod cider;
mod inventory;
mod recipes;
mod signal;
pub use cider::AppleCider;
pub use inventory::PotItem;
pub use recipes::{CookingRecipe, CookingRecipes, CookingStack};

const CLASS: &str = "vectorwing/farmersdelight/common/block/entity/CookingPotBlockEntity";
const ENTRY: &str = "vectorwing/farmersdelight/common/block/entity/CookingPotBlockEntity.class";
const CLASS_HASH: &str = "95616c7f73bdf9d72a224665ca5cf4368cc8e9b0961040085cee6e544c0d41da";
const PROGRESS: &str = "pumpkin_aot_cooking_progress";
const OUTPUT: &str = "pumpkin_aot_cooking_output";
const QUICK_MOVE: &str = "pumpkin_aot_cooking_quick_move";
const EXPERIENCE: &str = "pumpkin_aot_cooking_experience";
const MENU_ENTRY: &str =
    "vectorwing/farmersdelight/common/block/entity/container/CookingPotMenu.class";
const MENU_HASH: &str = "3df092760b2dd209b3ce8aba3d9d8a7d2a90abdb818f9b2225c7d50acc124658";

type Progress = unsafe extern "C" fn(i32, i32, i32, i32, i32, i32, *mut i32) -> i32;
type Output = unsafe extern "C" fn(i32, i32, i32) -> i32;
type QuickMove = unsafe extern "C" fn(i32, i32) -> i32;
type Experience = unsafe extern "C" fn(i32, f32, f64) -> i32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CookingProgress {
    pub elapsed: i32,
    pub duration: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CookingUpdate {
    pub progress: CookingProgress,
    pub finish_recipe: bool,
    pub inventory_changed: bool,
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
    quick_move: QuickMove,
    experience: Experience,
    signal: signal::Signal,
    slots: [usize; 3],
    remainder_overrides: BTreeMap<String, String>,
    _library: libloading::Library,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedCookingPot {
    /// Each slot supplies the current count and maximum stack size. Empty slots have count zero.
    pub fn comparator_signal(&self, slots: &[[i32; 2]]) -> Result<u8> {
        if slots.len() > 64 {
            return Err("El inventario supera el perfil de señal de comparador".into());
        }
        // SAFETY: The signal module reads the slot slice synchronously and checks its bounds.
        let signal = unsafe { (self.signal)(slots.as_ptr(), slots.len() as i32) };
        u8::try_from(signal)
            .ok()
            .filter(|signal| *signal <= 15)
            .ok_or_else(|| format!("Señal de comparador AOT fuera de rango: {signal}").into())
    }

    /// Destination start, exclusive end, and scan direction of the original quick-move menu.
    pub fn quick_move_route(&self, slot: i32, serving_container: bool) -> (i32, i32, bool) {
        // SAFETY: The emitter exports a pure integer function with this signature.
        let route = unsafe { (self.quick_move)(slot, i32::from(serving_container)) };
        (route & 255, (route >> 8) & 255, route >> 16 != 0)
    }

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
            inventory_changed: false,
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
    let menu = Cell::new(None);
    let signal_source = Cell::new(None);
    let ((library, symbols, layout), module, cache_hit) = prepare_cached(
        jar,
        cache,
        concat!(
            include_str!("cooking_pot.rs"),
            include_str!("cooking_pot/signal.rs"),
            include_str!("flow.rs")
        )
        .as_bytes(),
        |file, cache_hit| {
            let mut archive = zip::ZipArchive::new(file)?;
            let bytes = bytecode::read_entry(&mut archive, ENTRY, 128 * 1024)?;
            // shortcut: pin the class while world queries and Java objects are supplied by the host.
            if digest(bytes.as_slice())? != CLASS_HASH {
                return Err(format!(
                    "{ENTRY}: fuera del perfil Farmer’s Delight Refabricated 26.3-3.6.30"
                )
                .into());
            }
            if cache_hit {
                return Ok(bytes);
            }
            let menu_class = bytecode::read_entry(&mut archive, MENU_ENTRY, 128 * 1024)?;
            if digest(menu_class.as_slice())? != MENU_HASH {
                return Err(format!("{MENU_ENTRY}: menú fuera del perfil Farmer’s Delight").into());
            }
            menu.set(Some(lower_menu(&menu_class)?));
            signal_source.set(Some(signal::Source::read(&mut archive)?));
            Ok(bytes)
        },
        |bytes, target| {
            emit(
                bytes,
                target,
                &menu.take().ok_or("Falta el menú validado")?,
                &signal_source
                    .take()
                    .ok_or("Falta el bytecode del comparador")?,
            )
        },
        |path, class| {
            let library = native::load_library(path)?;
            // SAFETY: The export signatures are defined by this module's emitters.
            let symbols = unsafe {
                (
                    *library.get::<Progress>(PROGRESS.as_bytes())?,
                    *library.get::<Output>(OUTPUT.as_bytes())?,
                    *library.get::<QuickMove>(QUICK_MOVE.as_bytes())?,
                    *library.get::<Experience>(EXPERIENCE.as_bytes())?,
                    *library.get::<signal::Signal>(signal::SYMBOL.as_bytes())?,
                )
            };
            Ok((library, symbols, lower(class)?))
        },
    )?;
    let (progress, output, quick_move, experience, signal) = symbols;
    Ok(PreparedCookingPot {
        progress,
        output,
        quick_move,
        experience,
        signal,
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
        .ok_or_else(|| format!("{}: falta {name}{descriptor}", class.this_class))?;
    let body = bytecode::code_body(method)?;
    Ok(&body
        .bytecode
        .as_ref()
        .ok_or_else(|| format!("{}.{name}: falta el bytecode", class.this_class))?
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
    experience_increment: i64,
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
        experience_increment: lower_experience(&class)?,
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

struct MenuLayout {
    output: i64,
    player_start: i64,
    player_end: i64,
    container_start: i64,
    container_end: i64,
    ingredient_start: i64,
    ingredient_end: i64,
}

fn lower_menu(bytes: &[u8]) -> Result<MenuLayout> {
    use Opcode::*;
    let class = cafebabe::parse_class(bytes)?;
    let code = instructions(
        &class,
        "quickMoveStack",
        "(Lnet/minecraft/world/entity/player/Player;I)Lnet/minecraft/world/item/ItemStack;",
    )?;
    let number = |offset| match at(code, offset) {
        Some(Iconst0) => Ok(0),
        Some(Bipush(n @ 1..=45)) => Ok(i64::from(*n)),
        _ => Err(format!(
            "{MENU_ENTRY}.quickMoveStack@{offset}: índice de ranura incompatible"
        )),
    };
    for (offset, reverse) in [(61, true), (114, false), (131, false), (148, false)] {
        if !matches!(
            (at(code, offset), reverse),
            (Some(Iconst1), true) | (Some(Iconst0), false)
        ) || !matches!(at(code, offset + 1), Some(Invokevirtual(member))
                if bytecode::matches_member(member, class.this_class.as_ref(), "(Lnet/minecraft/world/item/ItemStack;IIZ)Z")
                && member.name_and_type.name == "moveItemStackTo")
        {
            return Err(format!(
                "{MENU_ENTRY}.quickMoveStack@{offset}: movimiento fuera del perfil"
            )
            .into());
        }
    }
    let player_start = number(0)?;
    let output = number(50)?;
    if output != number(73)? || output + 1 != player_start {
        return Err(
            format!("{MENU_ENTRY}.quickMoveStack: límite de inventario incompatible").into(),
        );
    }
    Ok(MenuLayout {
        output,
        player_start,
        player_end: player_start + number(4)?,
        container_start: number(110)?,
        container_end: number(112)?,
        ingredient_start: number(128)?,
        ingredient_end: number(129)?,
    })
}

fn emit_quick_move(object: &mut ObjectModule, layout: &MenuLayout) -> Result<()> {
    let config = object.target_config();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([AbiParam::new(types::I32); 2]);
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let symbol = object.declare_function(QUICK_MOVE, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, symbol.as_u32());
    let mut frontend = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut frontend);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let &[slot, container] = b.block_params(entry) else {
        unreachable!()
    };
    let pack = |start: i64, end: i64| start | (end << 8);
    let input = b.ins().iconst(
        types::I32,
        pack(layout.ingredient_start, layout.ingredient_end),
    );
    let serving = b.ins().iconst(
        types::I32,
        pack(layout.container_start, layout.container_end),
    );
    let from_player = b.ins().select(container, serving, input);
    let forward = pack(layout.player_start, layout.player_end);
    let normal = b.ins().iconst(types::I32, forward);
    let reverse = b.ins().iconst(types::I32, forward | (1_i64 << 16));
    let is_player = b
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThan, slot, layout.output);
    let not_output = b.ins().select(is_player, from_player, normal);
    let is_output = b.ins().icmp_imm_s(IntCC::Equal, slot, layout.output);
    let route = b.ins().select(is_output, reverse, not_output);
    b.ins().return_(&[route]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(symbol, &mut ctx)?;
    Ok(())
}

fn emit(
    bytes: &[u8],
    target: Arc<dyn TargetIsa>,
    menu: &MenuLayout,
    signal: &signal::Source,
) -> Result<Vec<u8>> {
    let constants = lower(bytes)?;
    let mut object = native::new_module(target)?;
    emit_progress(&mut object, &constants)?;
    emit_output(&mut object)?;
    emit_quick_move(&mut object, menu)?;
    emit_experience(&mut object, constants.experience_increment)?;
    signal.emit(&mut object)?;
    Ok(object.finish().emit()?)
}

fn lower_experience(class: &ClassFile<'_>) -> Result<i64> {
    use Opcode::*;
    let method = "splitAndSpawnExperience";
    let code = instructions(
        class,
        method,
        "(Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/phys/Vec3;IF)V",
    )?;
    for (offset, owner, name, descriptor) in [
        (4, "net/minecraft/util/Mth", "floor", "(F)I"),
        (13, "net/minecraft/util/Mth", "frac", "(F)F"),
        (25, "java/lang/Math", "random", "()D"),
        (
            42,
            "net/minecraft/world/entity/ExperienceOrb",
            "award",
            "(Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/phys/Vec3;I)V",
        ),
    ] {
        if !matches!(at(code, offset), Some(Invokestatic(member))
            if bytecode::matches_member(member, owner, descriptor) && member.name_and_type.name == name)
        {
            return Err(format!("{CLASS}.{method}@{offset}: se esperaba {owner}.{name}").into());
        }
    }
    match (
        at(code, 3),
        at(code, 12),
        at(code, 31),
        at(code, 32),
        at(code, 35),
    ) {
        (Some(Fmul), Some(Fmul), Some(Dcmpg), Some(Ifge(6)), Some(Iinc(4, amount @ 1))) => {
            Ok(i64::from(*amount))
        }
        _ => Err(format!("{CLASS}.{method}@35: redondeo incompatible").into()),
    }
}

fn emit_experience(object: &mut ObjectModule, increment: i64) -> Result<()> {
    let config = object.target_config();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([types::I32, types::F32, types::F64].map(AbiParam::new));
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let function = object.declare_function(EXPERIENCE, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, function.as_u32());
    let mut frontend = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut frontend);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let &[count, experience, roll] = b.block_params(entry) else {
        unreachable!()
    };
    let count = b.ins().fcvt_from_sint(types::F32, count);
    let product = b.ins().fmul(count, experience);
    let whole = b.ins().fcvt_to_sint_sat(types::I32, product);
    let base = b.ins().fcvt_from_sint(types::F32, whole);
    let fraction = b.ins().fsub(product, base);
    let fraction = b.ins().fpromote(types::F64, fraction);
    let round_up = b.ins().fcmp(FloatCC::LessThan, roll, fraction);
    let bumped = b.ins().iadd_imm_s(whole, increment);
    let result = b.ins().select(round_up, bumped, whole);
    b.ins().return_(&[result]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut ctx)?;
    Ok(())
}

fn emit_progress(object: &mut ObjectModule, constants: &CookingConstants) -> Result<()> {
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
