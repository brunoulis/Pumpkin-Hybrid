use super::{bytecode, digest};
use crate::Result;
use cafebabe::{ClassFile, bytecode::Opcode};
use cranelift_codegen::ir::{
    AbiParam, InstBuilder, MemFlagsData, UserFuncName, condcodes::IntCC, types,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use cranelift_object::ObjectModule;
use std::io::{Cursor, Read, Seek};

pub(super) const SYMBOL: &str = "pumpkin_aot_reborn_shift_stack";
pub(super) type Transfer = unsafe extern "C" fn(i32, i32, *mut TransferSlot, usize) -> i32;

const NESTED: &str = "META-INF/jars/RebornCore-6.2.1.jar";
const HASH: &str = "f2fc8ff95fb931a9dc2f52b5c43456e59e030d4f152133b940722b34776f0198";
const HANDLER: &str = "reborncore/common/screen/BuiltScreenHandler";
const ITEM: &str = "net/minecraft/world/item/ItemStack";

/// A candidate destination in menu order. An empty slot has count zero.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TransferSlot {
    pub(super) count: i32,
    pub(super) capacity: i32,
    pub(super) allowed: i32,
    pub(super) moved: i32,
}

impl TransferSlot {
    pub fn new(count: u8, capacity: u8, allowed: bool) -> Self {
        Self {
            count: i32::from(count),
            capacity: i32::from(capacity),
            allowed: i32::from(allowed),
            moved: 0,
        }
    }

    pub fn moved(&self) -> u8 {
        self.moved as u8
    }
}

pub(super) fn read(jar: &mut zip::ZipArchive<impl Read + Seek>) -> Result<Vec<u8>> {
    let reborn = bytecode::read_entry(jar, NESTED, 4 * 1024 * 1024)?;
    if digest(reborn.as_slice())? != HASH {
        return Err(format!("{NESTED}: menú fuera del perfil RebornCore 6.2.1").into());
    }
    bytecode::read_entry(
        &mut zip::ZipArchive::new(Cursor::new(reborn))?,
        &format!("{HANDLER}.class"),
        128 * 1024,
    )
}

fn method<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    name: &str,
    descriptor: &str,
) -> Result<&'a [(usize, Opcode<'bytes>)]> {
    let method = class
        .methods
        .iter()
        .find(|method| method.name == name && method.descriptor.to_string() == descriptor)
        .ok_or_else(|| format!("{HANDLER}: falta {name}{descriptor}"))?;
    Ok(&bytecode::code_body(method)?
        .bytecode
        .as_ref()
        .ok_or_else(|| format!("{HANDLER}.{name}: falta el bytecode"))?
        .opcodes)
}

pub(super) fn emit(object: &mut ObjectModule, bytes: &[u8]) -> Result<()> {
    let class = cafebabe::parse_class(bytes)?;
    let code = method(&class, "shiftItemStack", &format!("(L{ITEM};II)Z"))?;
    let at = |offset| {
        code.iter()
            .find_map(|(pc, op)| (*pc == offset).then_some(op))
    };
    use Opcode::*;
    for (pc, ok) in [
        (132, matches!(at(132), Some(Iinc(5, 1)))),
        (135, matches!(at(135), Some(Goto(-117)))),
        (180, matches!(at(180), Some(Ifeq(63)))),
        (243, matches!(at(243), Some(Iinc(5, 1)))),
        (246, matches!(at(246), Some(Goto(-105)))),
        (
            269,
            matches!(at(269), Some(Invokevirtual(call)) if call.name_and_type.name == "shiftItemStack"),
        ),
    ] {
        if !ok {
            return Err(format!("{HANDLER}.shiftItemStack@{pc}: recorrido incompatible").into());
        }
    }
    for (start, expected) in [(61, "min"), (114, "min"), (201, "min"), (212, "min")] {
        if !matches!(at(start), Some(Invokestatic(call))
            if call.name_and_type.name == expected && bytecode::matches_member(call,"java/lang/Math","(II)I"))
        {
            return Err(format!("{HANDLER}.shiftItemStack@{start}: falta Math.min(II)I").into());
        }
    }
    if !matches!(at(100), Some(Isub)) || !matches!(at(105), Some(Ifle(27))) {
        return Err(format!("{HANDLER}.shiftItemStack@100: límite de pila incompatible").into());
    }

    let config = object.target_config();
    let p = config.pointer_type();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([types::I32, types::I32, p, p].map(AbiParam::new));
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let id = object.declare_function(SYMBOL, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, id.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut front);
    let entry = b.create_block();
    let next = b.create_block();
    let step = b.create_block();
    let exit = b.create_block();
    b.append_block_params_for_function_params(entry);
    let index = b.append_block_param(next, p);
    let remaining = b.append_block_param(next, types::I32);
    let result = b.append_block_param(exit, types::I32);
    b.switch_to_block(entry);
    let &[count, capacity, slots, length] = b.block_params(entry) else {
        unreachable!()
    };
    let end = b.ins().iadd(length, length);
    let first = b.ins().iconst(p, 0);
    let zero = b.ins().iconst(types::I32, 0);
    b.ins().jump(next, &[first.into(), count.into()]);

    b.switch_to_block(next);
    let has_more = b.ins().icmp(IntCC::UnsignedLessThan, index, end);
    let has_items = b.ins().icmp_imm_s(IntCC::SignedGreaterThan, remaining, 0);
    let keep_going = b.ins().band(has_more, has_items);
    b.ins()
        .brif(keep_going, step, &[], exit, &[remaining.into()]);

    b.switch_to_block(step);
    let merging = b.ins().icmp(IntCC::UnsignedLessThan, index, length);
    let offset = b.ins().isub(index, length);
    let slot = b.ins().select(merging, index, offset);
    let bytes = b
        .ins()
        .imul_imm_s(slot, std::mem::size_of::<TransferSlot>() as i64);
    let record = b.ins().iadd(slots, bytes);
    let flags = MemFlagsData::new();
    let occupied = b.ins().load(
        types::I32,
        flags,
        record,
        std::mem::offset_of!(TransferSlot, count) as i32,
    );
    let slot_limit = b.ins().load(
        types::I32,
        flags,
        record,
        std::mem::offset_of!(TransferSlot, capacity) as i32,
    );
    let allowed = b.ins().load(
        types::I32,
        flags,
        record,
        std::mem::offset_of!(TransferSlot, allowed) as i32,
    );
    let nonempty = b.ins().icmp_imm_s(IntCC::SignedGreaterThan, occupied, 0);
    let phase_matches = b.ins().icmp(IntCC::Equal, merging, nonempty);
    let allowed = b.ins().icmp_imm_s(IntCC::NotEqual, allowed, 0);
    let fits = b.ins().band(phase_matches, allowed);
    let limit = b.ins().smin(capacity, slot_limit);
    let free = b.ins().isub(limit, occupied);
    let free = b.ins().smax(free, zero);
    let moved = b.ins().smin(remaining, free);
    let moved = b.ins().select(fits, moved, zero);
    let moved_offset = std::mem::offset_of!(TransferSlot, moved) as i32;
    let previous = b.ins().load(types::I32, flags, record, moved_offset);
    let total = b.ins().iadd(previous, moved);
    b.ins().store(flags, total, record, moved_offset);
    let remaining = b.ins().isub(remaining, moved);
    let index = b.ins().iadd_imm_s(index, 1);
    b.ins().jump(next, &[index.into(), remaining.into()]);
    b.switch_to_block(exit);
    b.ins().return_(&[result]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(id, &mut ctx)?;
    Ok(())
}
