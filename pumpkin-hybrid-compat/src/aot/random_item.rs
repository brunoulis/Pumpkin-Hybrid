use super::{bytecode, compile_only, digest, native, prepare_cached};
use crate::Result;
use cafebabe::bytecode::Opcode;
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, MemFlagsData, Type, UserFuncName, condcodes::IntCC, types},
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{FuncId, Linkage, Module};
use cranelift_object::ObjectModule;
use std::{
    io::Seek,
    path::{Path, PathBuf},
    sync::Arc,
};

const ENTRY: &str = "com/example/randomitem/RandomItemCommand.class";
const CLASS: &str = "com/example/randomitem/RandomItemCommand";
const JAR_HASH: &str = "6df7bb46d5e13dc22166d02ff2de79a03bc6f1d820c7d07f566bee98679de942";
const SYMBOL: &str = "pumpkin_aot_forge_random_item";
const MULTIPLIER: i64 = 0x5DEECE66D;
const MASK: i64 = (1 << 48) - 1;
pub const COMMAND: &str = "getRandomItem";
pub const MAX_DRAWS: u8 = 27;
pub const MAX_STACK: u8 = 64;

type Select = unsafe extern "C" fn(*mut u64, *const u8, u32, u32, u32, *mut [u32; 2]);

pub struct PreparedRandomItem {
    select: Select,
    _library: libloading::Library,
    pub module: PathBuf,
    pub cache_hit: bool,
}

pub struct JavaRandom(u64);

impl JavaRandom {
    pub fn seeded(seed: u64) -> Self {
        Self((seed ^ MULTIPLIER as u64) & MASK as u64)
    }
}

impl PreparedRandomItem {
    pub fn draw(
        &self,
        random: &mut JavaRandom,
        limits: &[u8],
        count: u8,
        max_stack: u8,
    ) -> Result<Vec<[u32; 2]>> {
        if !(1..=MAX_DRAWS).contains(&count) || !(1..=MAX_STACK).contains(&max_stack) {
            return Err("Argumentos de Random Items Command fuera de rango".into());
        }
        if limits.is_empty() {
            return Ok(Vec::new());
        }
        let pool = u32::try_from(i32::try_from(limits.len())?)?;
        let mut output = vec![[0; 2]; usize::from(count)];
        // SAFETY: select uses nextInt(pool) to index limits and writes count pairs.
        unsafe {
            (self.select)(
                &mut random.0,
                limits.as_ptr(),
                pool,
                count.into(),
                max_stack.into(),
                output.as_mut_ptr(),
            );
        }
        Ok(output)
    }
}

pub fn prepare_random_item(jar: &Path, cache: &Path) -> Result<PreparedRandomItem> {
    let ((library, select), module, cache_hit) = prepare_cached(
        jar,
        cache,
        include_bytes!("random_item.rs"),
        compile_only(|file| {
            // The loader entry point, permission, and overflow adapter use this release's contracts.
            if digest(&mut *file)? != JAR_HASH {
                return Err(
                    "Se esperaba el JAR original Random Items Command Forge 1.1 para 26.3".into(),
                );
            }
            file.rewind()?;
            let mut archive = zip::ZipArchive::new(file)?;
            bytecode::read_entry(&mut archive, ENTRY, 16 * 1024)
        }),
        emit,
        |path, _| {
            let library = native::load_library(path)?;
            // SAFETY: emit defines SYMBOL with Select's C signature.
            let select = unsafe { *library.get::<Select>(SYMBOL.as_bytes())? };
            Ok((library, select))
        },
    )?;
    Ok(PreparedRandomItem {
        select,
        _library: library,
        module,
        cache_hit,
    })
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    let class = cafebabe::parse_class(bytes)?;
    let method = class
        .methods
        .iter()
        .find(|method| {
            method.name == "give"
                && method.descriptor.to_string() == "(Lnet/minecraft/server/level/ServerPlayer;II)I"
        })
        .ok_or("RandomItemCommand.give: falta el método")?;
    let code = bytecode::code_body(method)?
        .bytecode
        .as_ref()
        .ok_or("RandomItemCommand.give: falta bytecode")?;
    let at = |offset| {
        code.opcodes
            .iter()
            .find(|(index, _)| *index == offset)
            .map(|(_, opcode)| opcode)
    };
    let call = |offset, owner, name, descriptor| {
        matches!(at(offset), Some(Opcode::Invokestatic(member) | Opcode::Invokevirtual(member))
            if bytecode::matches_member(member, owner, descriptor) && member.name_and_type.name == name)
    };
    if &*class.this_class != CLASS
        || !call(94, "java/util/Random", "nextInt", "(I)I")
        || !call(116, "java/lang/Math", "min", "(II)I")
        || !call(129, "java/lang/Math", "max", "(II)I")
        || !call(132, "java/util/Random", "nextInt", "(I)I")
        || !matches!(
            (at(76), at(77), at(126), at(135), at(136), at(164)),
            (
                Some(Opcode::Iload(1)),
                Some(Opcode::IfIcmpge(_)),
                Some(Opcode::Iconst1),
                Some(Opcode::Iconst1),
                Some(Opcode::Iadd),
                Some(Opcode::Iinc(4, 1))
            )
        )
    {
        return Err("RandomItemCommand.give: bucle o selección fuera del perfil AOT".into());
    }

    let mut object = native::new_module(target)?;
    let config = object.target_config();
    let p = config.pointer_type();
    let next_int = emit_next_int(&mut object, p)?;

    let mut context = object.make_context();
    context
        .func
        .signature
        .params
        .extend([p, p, types::I32, types::I32, types::I32, p].map(AbiParam::new));
    let select = object.declare_function(SYMBOL, Linkage::Export, &context.func.signature)?;
    context.func.name = UserFuncName::user(0, select.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = b.create_block();
    let check = b.create_block();
    let draw = b.create_block();
    let end = b.create_block();
    let index = b.append_block_param(check, types::I32);
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let args = b.block_params(entry).to_vec();
    let [seed, limits, pool, count, max_stack, output] = args[..] else {
        return Err("Firma inesperada de Random Items Command".into());
    };
    let next_int = object.declare_func_in_func(next_int, b.func);
    let zero = b.ins().iconst(types::I32, 0);
    b.ins().jump(check, &[zero.into()]);
    b.switch_to_block(check);
    let more = b.ins().icmp(IntCC::UnsignedLessThan, index, count);
    b.ins().brif(more, draw, &[], end, &[]);

    b.switch_to_block(draw);
    let sample = b.ins().call(next_int, &[seed, pool]);
    let item = b.inst_results(sample)[0];
    let offset = if p == types::I32 {
        item
    } else {
        b.ins().uextend(p, item)
    };
    let address = b.ins().iadd(limits, offset);
    let limit = b.ins().uload8(types::I32, MemFlagsData::new(), address, 0);
    let under_user_limit = b.ins().icmp(IntCC::SignedLessThan, limit, max_stack);
    let limit = b.ins().select(under_user_limit, limit, max_stack);
    let zero_limit = b.ins().icmp_imm_s(IntCC::Equal, limit, 0);
    let one = b.ins().iconst(types::I32, 1);
    let bound = b.ins().select(zero_limit, one, limit);
    let sample = b.ins().call(next_int, &[seed, bound]);
    let size = b.inst_results(sample)[0];
    let size = b.ins().iadd_imm_s(size, 1);
    let offset = if p == types::I32 {
        index
    } else {
        b.ins().uextend(p, index)
    };
    let offset = b.ins().ishl_imm_s(offset, 3);
    let slot = b.ins().iadd(output, offset);
    b.ins().store(MemFlagsData::new(), item, slot, 0);
    b.ins().store(MemFlagsData::new(), size, slot, 4);
    let next = b.ins().iadd_imm_s(index, 1);
    b.ins().jump(check, &[next.into()]);
    b.switch_to_block(end);
    b.ins().return_(&[]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(select, &mut context)?;
    Ok(object.finish().emit()?)
}

fn emit_next_int(object: &mut ObjectModule, pointer: Type) -> Result<FuncId> {
    let config = object.target_config();
    let mut context = object.make_context();
    context
        .func
        .signature
        .params
        .extend([pointer, types::I32].map(AbiParam::new));
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(types::I32));
    let function = object.declare_function(
        "java_random_next_int",
        Linkage::Local,
        &context.func.signature,
    )?;
    context.func.name = UserFuncName::user(0, function.as_u32());

    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = b.create_block();
    let next = b.create_block();
    let power_of_two = b.create_block();
    let rejection = b.create_block();
    let done = b.create_block();
    let result = b.append_block_param(done, types::I32);
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let seed = b.block_params(entry)[0];
    let bound = b.block_params(entry)[1];
    let mask = b.ins().iadd_imm_s(bound, -1);
    let power = b.ins().band(bound, mask);
    let power = b.ins().icmp_imm_s(IntCC::Equal, power, 0);
    b.ins().jump(next, &[]);

    b.switch_to_block(next);
    let state = b.ins().load(types::I64, MemFlagsData::new(), seed, 0);
    let state = b.ins().imul_imm_s(state, MULTIPLIER);
    let state = b.ins().iadd_imm_s(state, 11);
    let state = b.ins().band_imm_s(state, MASK);
    b.ins().store(MemFlagsData::new(), state, seed, 0);
    let bits = b.ins().ushr_imm_s(state, 17);
    b.ins().brif(power, power_of_two, &[], rejection, &[]);

    b.switch_to_block(power_of_two);
    let wide_bound = b.ins().uextend(types::I64, bound);
    let scaled = b.ins().imul(bits, wide_bound);
    let scaled = b.ins().ushr_imm_s(scaled, 31);
    let value = b.ins().ireduce(types::I32, scaled);
    b.ins().jump(done, &[value.into()]);

    b.switch_to_block(rejection);
    let bits = b.ins().ireduce(types::I32, bits);
    let value = b.ins().urem(bits, bound);
    let excess = b.ins().isub(bits, value);
    let adjusted = b.ins().iadd(excess, mask);
    let accept = b
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, adjusted, 0);
    b.ins().brif(accept, done, &[value.into()], next, &[]);

    b.switch_to_block(done);
    b.ins().return_(&[result]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut context)?;
    Ok(function)
}
