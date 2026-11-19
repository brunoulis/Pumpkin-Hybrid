use super::{bytecode, digest, instructions};
use crate::{
    Result,
    aot::flow::{self, Transfer},
};
use cafebabe::{
    MethodAccessFlags,
    attributes::{AttributeData, CodeData, StackMapEntry, VerificationType},
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable},
};
use cranelift_codegen::ir::{
    AbiParam, Block, InstBuilder, MemFlagsData, Type, UserFuncName, Value, condcodes::IntCC, types,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{Linkage, Module};
use cranelift_object::ObjectModule;

const MATH: &str = "vectorwing/farmersdelight/common/utility/MathUtils";
const HANDLER: &str = "vectorwing/farmersdelight/refabricated/inventory/ItemStackHandler";
const HANDLER_HASH: &str = "470504af07a925e44090c78505c6a264ec4712d1e93ea8ace1ccd994fd8e16e3";
const POT_HANDLER_HASH: &str = "18030b9631aab4cb4a7191a9df99cfb4ecb037ddaed65daa4452e8670679991c";
const ITEM: &str = "net/minecraft/world/item/ItemStack";
const METHOD: &str = "calcRedstoneFromItemHandler";
pub(super) const SYMBOL: &str = "pumpkin_aot_cooking_pot_signal";
pub(super) type Signal = unsafe extern "C" fn(*const [i32; 2], i32) -> i32;

pub(super) struct Source {
    math: Vec<u8>,
    slot_limit: i32,
}

impl Source {
    pub(super) fn read(
        archive: &mut zip::ZipArchive<impl std::io::Read + std::io::Seek>,
    ) -> Result<Self> {
        let math = bytecode::read_entry(archive, &format!("{MATH}.class"), 64 * 1024)?;
        let handler = bytecode::read_entry(archive, &format!("{HANDLER}.class"), 64 * 1024)?;
        let pot_handler =
            bytecode::read_entry(archive, &format!("{}$1.class", super::CLASS), 64 * 1024)?;
        if digest(handler.as_slice())? != HANDLER_HASH
            || digest(pot_handler.as_slice())? != POT_HANDLER_HASH
        {
            return Err(format!("{HANDLER}: inventario fuera del perfil del comparador").into());
        }
        let class = cafebabe::parse_class(&handler)?;
        let slot_limit = match instructions(&class, "getSlotLimit", "(I)I")? {
            [(_, Opcode::Bipush(limit @ 1..=99)), (_, Opcode::Ireturn)]
                if &*class.this_class == HANDLER =>
            {
                i32::from(*limit)
            }
            _ => return Err(format!("{HANDLER}.getSlotLimit: límite fuera del perfil").into()),
        };
        Ok(Self { math, slot_limit })
    }

    pub(super) fn emit(&self, object: &mut ObjectModule) -> Result<()> {
        let class = cafebabe::parse_class(&self.math)
            .map_err(|error| format!("{MATH}.{METHOD}: {error}"))?;
        let descriptor = format!("(L{HANDLER};)I");
        let mut methods = class
            .methods
            .iter()
            .filter(|method| method.name == METHOD && method.descriptor.to_string() == descriptor);
        let method = methods
            .next()
            .ok_or_else(|| format!("{MATH}.{METHOD}: falta el método"))?;
        if methods.next().is_some()
            || &*class.this_class != MATH
            || class.major_version != 69
            || class.minor_version != 0
            || class.super_class.as_deref() != Some("java/lang/Object")
            || !class.interfaces.is_empty()
            || !method.access_flags.contains(MethodAccessFlags::STATIC)
            || method.access_flags.intersects(
                MethodAccessFlags::NATIVE
                    | MethodAccessFlags::SYNCHRONIZED
                    | MethodAccessFlags::ABSTRACT,
            )
        {
            return Err(format!("{MATH}.{METHOD}: método fuera del perfil").into());
        }
        verify_initializer(&class)?;
        let body = bytecode::code_body(method)?;
        let code = &body
            .bytecode
            .as_ref()
            .ok_or("Falta el bytecode del comparador")?
            .opcodes;
        if usize::from(body.max_locals) != LAYOUT.len() || body.max_stack > 16 {
            return Err(format!("{MATH}.{METHOD}: marco de locales fuera del perfil").into());
        }
        compile(object, code, body, self.slot_limit)
            .map_err(|error| format!("{MATH}.{METHOD}: {error}").into())
    }
}

fn verify_initializer(class: &cafebabe::ClassFile<'_>) -> Result<()> {
    use Opcode::*;
    let code = instructions(class, "<clinit>", "()V")?;
    // The original initializer creates RAND. The lowered method never reads that field.
    match code {
        [
            (_, New(random)),
            (_, Dup),
            (_, Invokespecial(init)),
            (_, Putstatic(field)),
            (_, Return),
        ] if random == "java/util/Random"
            && init.name_and_type.name == "<init>"
            && bytecode::matches_member(init, "java/util/Random", "()V")
            && field.name_and_type.name == "RAND"
            && bytecode::matches_member(field, MATH, "Ljava/util/Random;")
            && class
                .methods
                .iter()
                .filter(|method| method.name == "<clinit>")
                .count()
                == 1
            && class
                .fields
                .iter()
                .filter(|field| {
                    field.name == "RAND"
                        && field.descriptor.to_string() == "Ljava/util/Random;"
                        && field
                            .access_flags
                            .contains(cafebabe::FieldAccessFlags::STATIC)
                })
                .count()
                == 1 =>
        {
            Ok(())
        }
        _ => Err(format!("{MATH}.<clinit>: inicialización fuera del perfil").into()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Inventory,
    Stack,
    Int,
    Float,
}

impl Kind {
    fn ty(self) -> Type {
        match self {
            Self::Float => types::F32,
            _ => types::I32,
        }
    }
}

const LAYOUT: [Kind; 5] = [
    Kind::Inventory,
    Kind::Int,
    Kind::Float,
    Kind::Int,
    Kind::Stack,
];

fn classify(opcode: &Opcode<'_>) -> Transfer {
    match *opcode {
        Opcode::Goto(delta) => Transfer::Jump(delta),
        Opcode::Ifnonnull(delta)
        | Opcode::Ifne(delta)
        | Opcode::Ifle(delta)
        | Opcode::IfIcmpge(delta) => Transfer::Conditional(delta),
        Opcode::Ireturn => Transfer::Exit,
        _ => Transfer::Fallthrough,
    }
}

#[derive(Clone)]
struct Frame {
    initialized: u16,
    stack: Vec<Kind>,
}

fn frames(body: &CodeData<'_>, blocks: &[flow::BasicBlock<'_, '_>]) -> Result<Vec<Option<Frame>>> {
    let invalid = || "StackMapTable fuera del perfil del comparador";
    let mut tables = body
        .attributes
        .iter()
        .filter_map(|attribute| match &attribute.data {
            AttributeData::StackMapTable(table) => Some(table),
            _ => None,
        });
    let table = tables.next().ok_or_else(invalid)?;
    if tables.next().is_some() {
        return Err(invalid().into());
    }
    let kind = |ty: &VerificationType<'_>| match ty {
        VerificationType::Integer => Ok(Kind::Int),
        VerificationType::Float => Ok(Kind::Float),
        VerificationType::Object { class_name } if class_name == HANDLER => Ok(Kind::Inventory),
        VerificationType::Object { class_name } if class_name == ITEM => Ok(Kind::Stack),
        _ => Err(invalid()),
    };
    let mut offset = 0;
    let mut locals = vec![Kind::Inventory];
    let mut frames = vec![None; blocks.len()];
    for frame in table {
        let (delta, stack) = match frame {
            StackMapEntry::Same { offset_delta } => (*offset_delta, Vec::new()),
            StackMapEntry::SameLocals1StackItem {
                offset_delta,
                stack,
            } => (*offset_delta, vec![kind(stack)?]),
            StackMapEntry::Chop {
                offset_delta,
                chop_count,
            } => {
                locals.truncate(
                    locals
                        .len()
                        .checked_sub(usize::from(*chop_count))
                        .ok_or_else(invalid)?,
                );
                (*offset_delta, Vec::new())
            }
            StackMapEntry::Append {
                offset_delta,
                locals: added,
            } => {
                for local in added {
                    locals.push(kind(local)?);
                }
                (*offset_delta, Vec::new())
            }
            StackMapEntry::FullFrame {
                offset_delta,
                locals: entries,
                stack,
            } => {
                locals = entries
                    .iter()
                    .map(kind)
                    .collect::<std::result::Result<_, _>>()?;
                (
                    *offset_delta,
                    stack
                        .iter()
                        .map(kind)
                        .collect::<std::result::Result<_, _>>()?,
                )
            }
        };
        offset += usize::from(delta);
        if !LAYOUT.starts_with(&locals) {
            return Err(
                format!("bytecode @{offset}: locales incompatibles con StackMapTable").into(),
            );
        }
        let index = blocks
            .binary_search_by_key(&offset, |block| block.code[0].0)
            .map_err(|_| invalid())?;
        frames[index] = Some(Frame {
            initialized: (1 << locals.len()) - 1,
            stack,
        });
        offset += 1;
    }
    for block in blocks {
        if !matches!(
            classify(&block.code.last().unwrap().1),
            Transfer::Fallthrough | Transfer::Exit
        ) && let Some(target) = block.next[0]
            && target != 0
            && frames[target].is_none()
        {
            return Err(format!(
                "bytecode @{}: salto sin StackMapTable",
                blocks[target].code[0].0
            )
            .into());
        }
    }
    Ok(frames)
}

fn compile(
    object: &mut ObjectModule,
    code: &[flow::Instruction<'_>],
    body: &CodeData<'_>,
    slot_limit: i32,
) -> Result<()> {
    let flow = flow::blocks(code, classify)?;
    let frames = frames(body, &flow)?;
    flow::verify_locals(&flow, LAYOUT.len(), 1, |index| {
        frames[index].as_ref().map(|frame| frame.initialized)
    })?;
    let config = object.target_config();
    let mut ctx = object.make_context();
    let pointer = config.pointer_type();
    ctx.func
        .signature
        .params
        .extend([pointer, types::I32].map(AbiParam::new));
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let function = object.declare_function(SYMBOL, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, function.as_u32());
    let mut frontend = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut frontend);
    let entry = b.create_block();
    let failure = b.create_block();
    let blocks: Vec<_> = flow.iter().map(|_| b.create_block()).collect();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let slots = b.block_params(entry)[0];
    let count = b.block_params(entry)[1];
    let locals = LAYOUT.map(|kind| b.declare_var(kind.ty()));
    let present = b
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, count, 0);
    let present = b.ins().uextend(types::I32, present);
    b.def_var(locals[0], present);
    let fuel = b.declare_var(types::I32);
    let budget = b.ins().iconst(types::I32, 512);
    b.def_var(fuel, budget);
    b.ins().jump(blocks[0], &[]);

    let mut lower = Lower {
        b: &mut b,
        slots,
        count,
        pointer,
        slot_limit,
        failure,
        locals,
        stack: Vec::new(),
    };
    let mut incoming = vec![None; blocks.len()];
    incoming[0] = Some(Vec::new());
    let mut queue = vec![0];
    while let Some(index) = queue.pop() {
        let block = blocks[index];
        let basic = &flow[index];
        lower.b.switch_to_block(block);
        let frame = incoming[index].as_ref().unwrap();
        if let Some(declared) = &frames[index]
            && frame != &declared.stack
        {
            return Err(format!(
                "bytecode @{}: pila incompatible con StackMapTable",
                basic.code[0].0
            )
            .into());
        }
        lower.stack = frame
            .iter()
            .copied()
            .zip(lower.b.block_params(block).iter().copied())
            .collect();
        let steps = lower.b.use_var(fuel);
        let exhausted = lower.b.ins().icmp_imm_s(IntCC::Equal, steps, 0);
        let execute = lower.b.create_block();
        lower.b.ins().brif(exhausted, failure, &[], execute, &[]);
        lower.b.switch_to_block(execute);
        let steps = lower.b.ins().iadd_imm_s(steps, -1);
        lower.b.def_var(fuel, steps);

        let mut condition = None;
        for (offset, opcode) in basic.code {
            condition = lower
                .step(opcode)
                .map_err(|error| format!("bytecode @{offset}: {error}"))?;
            if lower.stack.len() > usize::from(body.max_stack) {
                return Err(format!("bytecode @{offset}: se supera max_stack").into());
            }
        }
        let (_, last) = basic.code.last().unwrap();
        if matches!(last, Opcode::Ireturn) {
            continue;
        }
        let frame: Vec<_> = lower.stack.iter().map(|(kind, _)| *kind).collect();
        let args: Vec<_> = lower
            .stack
            .iter()
            .map(|(_, value)| (*value).into())
            .collect();
        for target in basic.next.into_iter().flatten() {
            match &incoming[target] {
                Some(expected) if *expected != frame => {
                    return Err(format!(
                        "bytecode @{}: pila incompatible al unir ramas",
                        flow[target].code[0].0
                    )
                    .into());
                }
                Some(_) => (),
                None => {
                    for kind in &frame {
                        lower.b.append_block_param(blocks[target], kind.ty());
                    }
                    incoming[target] = Some(frame.clone());
                    queue.push(target);
                }
            }
        }
        let [Some(next), otherwise] = basic.next else {
            return Err("Bloque sin continuación".into());
        };
        if let Some(otherwise) = otherwise {
            lower.b.ins().brif(
                condition.ok_or("Falta la condición del salto")?,
                blocks[next],
                &args,
                blocks[otherwise],
                &args,
            );
        } else {
            lower.b.ins().jump(blocks[next], &args);
        }
    }
    b.switch_to_block(failure);
    let status = b.ins().iconst(types::I32, -1);
    b.ins().return_(&[status]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut ctx)?;
    Ok(())
}

struct Lower<'a, 'b> {
    b: &'a mut FunctionBuilder<'b>,
    slots: Value,
    count: Value,
    pointer: Type,
    slot_limit: i32,
    failure: Block,
    locals: [Variable; LAYOUT.len()],
    stack: Vec<(Kind, Value)>,
}

impl Lower<'_, '_> {
    fn pop(&mut self, expected: Kind) -> Result<Value> {
        match self.stack.pop() {
            Some((kind, value)) if kind == expected => Ok(value),
            _ => Err(format!("Se esperaba {expected:?} en la pila").into()),
        }
    }

    fn step(&mut self, opcode: &Opcode<'_>) -> Result<Option<Value>> {
        use Kind::*;
        use Opcode::*;
        let (kind, value) = match *opcode {
            Aload(slot) | Iload(slot) | Fload(slot) => {
                let kind = local_kind(opcode, slot)?;
                (kind, self.b.use_var(self.locals[usize::from(slot)]))
            }
            Astore(slot) | Istore(slot) | Fstore(slot) => {
                let value = self.pop(local_kind(opcode, slot)?)?;
                self.b.def_var(self.locals[usize::from(slot)], value);
                return Ok(None);
            }
            Iinc(slot, delta) => {
                local_kind(opcode, slot)?;
                let local = self.locals[usize::from(slot)];
                let value = self.b.use_var(local);
                let value = self.b.ins().iadd_imm_s(value, i64::from(delta));
                self.b.def_var(local, value);
                return Ok(None);
            }
            Iconst0 | Iconst1 => (
                Int,
                self.b
                    .ins()
                    .iconst(types::I32, i64::from(matches!(opcode, Iconst1))),
            ),
            Fconst0 => (Float, self.b.ins().f32const(0.0)),
            Ldc(Loadable::LiteralConstant(LiteralConstant::Float(value)))
            | LdcW(Loadable::LiteralConstant(LiteralConstant::Float(value))) => {
                (Float, self.b.ins().f32const(value))
            }
            I2f => {
                let value = self.pop(Int)?;
                (Float, self.b.ins().fcvt_from_sint(types::F32, value))
            }
            Iadd => {
                let right = self.pop(Int)?;
                let left = self.pop(Int)?;
                (Int, self.b.ins().iadd(left, right))
            }
            Fadd | Fdiv | Fmul => {
                let right = self.pop(Float)?;
                let left = self.pop(Float)?;
                let value = match opcode {
                    Fadd => self.b.ins().fadd(left, right),
                    Fdiv => self.b.ins().fdiv(left, right),
                    _ => self.b.ins().fmul(left, right),
                };
                (Float, value)
            }
            Ifnonnull(_) | Ifne(_) | Ifle(_) => {
                let (kind, condition) = match opcode {
                    Ifnonnull(_) => (Inventory, IntCC::NotEqual),
                    Ifne(_) => (Int, IntCC::NotEqual),
                    _ => (Int, IntCC::SignedLessThanOrEqual),
                };
                let value = self.pop(kind)?;
                return Ok(Some(self.b.ins().icmp_imm_s(condition, value, 0)));
            }
            IfIcmpge(_) => {
                let right = self.pop(Int)?;
                let left = self.pop(Int)?;
                return Ok(Some(self.b.ins().icmp(
                    IntCC::SignedGreaterThanOrEqual,
                    left,
                    right,
                )));
            }
            Goto(_) => return Ok(None),
            Ireturn => {
                let value = self.pop(Int)?;
                if !self.stack.is_empty() {
                    return Err("ireturn con pila no vacía".into());
                }
                self.b.ins().return_(&[value]);
                return Ok(None);
            }
            Invokevirtual(ref member) | Invokestatic(ref member) => {
                self.call(member, matches!(opcode, Invokestatic(_)))?
            }
            _ => return Err(format!("Instrucción fuera del perfil: {opcode:?}").into()),
        };
        self.stack.push((kind, value));
        Ok(None)
    }

    fn call(
        &mut self,
        member: &cafebabe::constant_pool::MemberRef<'_>,
        static_call: bool,
    ) -> Result<(Kind, Value)> {
        let is = |owner, name, descriptor| {
            member.name_and_type.name == name && bytecode::matches_member(member, owner, descriptor)
        };
        if static_call && is("java/lang/Math", "min", "(II)I") {
            let right = self.pop(Kind::Int)?;
            let left = self.pop(Kind::Int)?;
            return Ok((Kind::Int, self.b.ins().smin(left, right)));
        }
        if static_call && is("net/minecraft/util/Mth", "floor", "(F)I") {
            let float = self.pop(Kind::Float)?;
            let floor = self.b.ins().floor(float);
            return Ok((Kind::Int, self.b.ins().fcvt_to_sint_sat(types::I32, floor)));
        }
        if !static_call {
            if is(HANDLER, "getSlotCount", "()I") {
                self.require_inventory()?;
                return Ok((Kind::Int, self.count));
            }
            if is(HANDLER, "getSlotLimit", "(I)I") {
                self.pop(Kind::Int)?;
                self.require_inventory()?;
                return Ok((
                    Kind::Int,
                    self.b.ins().iconst(types::I32, i64::from(self.slot_limit)),
                ));
            }
            if is(
                HANDLER,
                "getStackInSlot",
                "(I)Lnet/minecraft/world/item/ItemStack;",
            ) {
                let slot = self.pop(Kind::Int)?;
                self.require_inventory()?;
                let in_range = self.b.ins().icmp(IntCC::UnsignedLessThan, slot, self.count);
                self.require(in_range);
                return Ok((Kind::Stack, slot));
            }
            if is(ITEM, "isEmpty", "()Z") || is(ITEM, "getCount", "()I") {
                let count = self.load_stack_field(0)?;
                let value = if is(ITEM, "isEmpty", "()Z") {
                    let empty = self.b.ins().icmp_imm_s(IntCC::Equal, count, 0);
                    self.b.ins().uextend(types::I32, empty)
                } else {
                    count
                };
                return Ok((Kind::Int, value));
            }
            if is(ITEM, "getMaxStackSize", "()I") {
                return Ok((Kind::Int, self.load_stack_field(4)?));
            }
        }
        Err(format!("Llamada fuera del perfil: {}", member.name_and_type.name).into())
    }

    fn require_inventory(&mut self) -> Result<()> {
        let handle = self.pop(Kind::Inventory)?;
        let present = self.b.ins().icmp_imm_s(IntCC::NotEqual, handle, 0);
        self.require(present);
        Ok(())
    }

    fn require(&mut self, condition: Value) {
        let passed = self.b.create_block();
        self.b.ins().brif(condition, passed, &[], self.failure, &[]);
        self.b.switch_to_block(passed);
    }

    fn load_stack_field(&mut self, offset: i32) -> Result<Value> {
        let slot = self.pop(Kind::Stack)?;
        // Only an in-bounds getStackInSlot can create a Stack value.
        let slot = if self.pointer == types::I64 {
            self.b.ins().uextend(self.pointer, slot)
        } else {
            slot
        };
        let offset_in_slots = self.b.ins().imul_imm_s(slot, 8);
        let address = self.b.ins().iadd(self.slots, offset_in_slots);
        Ok(self
            .b
            .ins()
            .load(types::I32, MemFlagsData::new(), address, offset))
    }
}

fn local_kind(opcode: &Opcode<'_>, slot: u16) -> Result<Kind> {
    let kind = LAYOUT.get(usize::from(slot)).copied();
    match (opcode, kind) {
        (Opcode::Aload(_) | Opcode::Astore(_), Some(kind @ (Kind::Inventory | Kind::Stack)))
        | (Opcode::Iload(_) | Opcode::Istore(_) | Opcode::Iinc(..), Some(kind @ Kind::Int))
        | (Opcode::Fload(_) | Opcode::Fstore(_), Some(kind @ Kind::Float)) => Ok(kind),
        _ => Err(format!("Tipo incompatible para el local {slot}").into()),
    }
}
