use super::*;
use cafebabe::{
    attributes::{AttributeData, CodeData, StackMapEntry, VerificationType},
    constant_pool::MemberRef,
};
use cranelift_codegen::{
    ir::{
        AbiParam, Block as ClifBlock, FuncRef, InstBuilder, MemFlagsData, SigRef, UserFuncName,
        Value, condcodes::IntCC, types,
    },
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{Linkage, Module};
use cranelift_object::ObjectModule;
use std::{collections::BTreeSet, sync::Arc};

pub(super) fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    let class = cafebabe::parse_class(bytes)?;
    let check = method(&class, CHECK, CHECK_DESCRIPTOR)?;
    let search = method(&class, SEARCH, SEARCH_DESCRIPTOR)?;
    let palette = names(&class, check)?;
    let mut object = native::new_module(target)?;
    let predicate = compile(&mut object, "position_is_safe", check, &palette, None)?;
    compile(&mut object, SYMBOL, search, &palette, Some(predicate))?;
    Ok(object.finish().emit()?)
}

#[derive(Clone, Copy)]
enum Slot {
    Position([Variable; 3]),
    Level,
    Int(Variable),
    Description(Variable),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LocalType {
    Position,
    Level,
    Int,
    Description,
}

const SEARCH_LOCALS: [LocalType; 11] = [
    LocalType::Position,
    LocalType::Level,
    LocalType::Int,
    LocalType::Int,
    LocalType::Int,
    LocalType::Int,
    LocalType::Int,
    LocalType::Int,
    LocalType::Int,
    LocalType::Int,
    LocalType::Position,
];
const CHECK_LOCALS: [LocalType; 7] = [
    LocalType::Position,
    LocalType::Level,
    LocalType::Position,
    LocalType::Description,
    LocalType::Description,
    LocalType::Position,
    LocalType::Description,
];

#[derive(Clone, Copy)]
enum StackValue {
    Position([Value; 3]),
    Level,
    Int(Value),
    State { position: [Value; 3], packed: Value },
    Block(Value),
    Description(Value),
    Literal(Value),
    Shape(Value),
    Set,
    NewPosition(usize),
    Optional(Option<[Value; 3]>),
}

type Instruction<'a> = (usize, Opcode<'a>);

struct BasicBlock<'a, 'bytes> {
    code: &'a [Instruction<'bytes>],
    next: [Option<usize>; 2],
}

#[derive(Clone, Copy)]
enum Branch {
    Goto,
    Zero(IntCC),
    Compare(IntCC),
}

fn branch(opcode: &Opcode<'_>) -> Option<(i32, Branch)> {
    use Opcode::*;
    Some(match *opcode {
        Goto(offset) => (offset, Branch::Goto),
        Ifeq(offset) => (offset, Branch::Zero(IntCC::Equal)),
        Ifne(offset) => (offset, Branch::Zero(IntCC::NotEqual)),
        IfIcmpeq(offset) => (offset, Branch::Compare(IntCC::Equal)),
        IfIcmpne(offset) => (offset, Branch::Compare(IntCC::NotEqual)),
        IfIcmpgt(offset) => (offset, Branch::Compare(IntCC::SignedGreaterThan)),
        _ => return None,
    })
}

fn is_return(opcode: &Opcode<'_>) -> bool {
    matches!(opcode, Opcode::Areturn | Opcode::Ireturn)
}

fn flow<'a, 'bytes>(code: &'a [Instruction<'bytes>]) -> Result<Vec<BasicBlock<'a, 'bytes>>> {
    if code.is_empty() || code.len() > 512 {
        return Err("Número de instrucciones fuera del perfil de búsqueda".into());
    }
    let jump = |offset: usize, delta: i32| {
        offset
            .checked_add_signed(delta as isize)
            .and_then(|dest| code.binary_search_by_key(&dest, |step| step.0).ok())
            .ok_or_else(|| format!("bytecode @{offset}: destino de salto inválido"))
    };
    let mut starts = BTreeSet::from([0]);
    for (index, (offset, opcode)) in code.iter().enumerate() {
        if let Some((delta, _)) = branch(opcode) {
            starts.insert(jump(*offset, delta)?);
        }
        if (branch(opcode).is_some() || is_return(opcode)) && index + 1 < code.len() {
            starts.insert(index + 1);
        }
    }
    let starts: Vec<_> = starts.into_iter().collect();
    starts
        .iter()
        .enumerate()
        .map(|(index, start)| {
            let following = (index + 1 < starts.len()).then_some(index + 1);
            let end = following.map_or(code.len(), |next| starts[next]);
            let instructions = &code[*start..end];
            let (offset, opcode) = &code[end - 1];
            let next = if let Some((delta, kind)) = branch(opcode) {
                let destination = jump(*offset, delta)?;
                let target = starts
                    .binary_search(&destination)
                    .map_err(|_| "Falta el bloque de salto")?;
                let fallthrough = match kind {
                    Branch::Goto => None,
                    _ => Some(
                        following
                            .ok_or_else(|| format!("bytecode @{offset}: rama sin continuación"))?,
                    ),
                };
                [Some(target), fallthrough]
            } else if is_return(opcode) {
                [None, None]
            } else {
                [
                    Some(
                        following
                            .ok_or_else(|| format!("bytecode @{offset}: método sin retorno"))?,
                    ),
                    None,
                ]
            };
            Ok(BasicBlock {
                code: instructions,
                next,
            })
        })
        .collect()
}

fn declared_locals(values: &[VerificationType<'_>]) -> Result<Vec<Option<LocalType>>> {
    values
        .iter()
        .map(|value| {
            Ok(Some(match value {
                VerificationType::Top => return Ok(None),
                VerificationType::Integer => LocalType::Int,
                VerificationType::Object { class_name } => match class_name.as_ref() {
                    BLOCK_POS => LocalType::Position,
                    LEVEL => LocalType::Level,
                    "java/lang/String" => LocalType::Description,
                    _ => return Err("Tipo de referencia fuera del StackMapTable admitido".into()),
                },
                _ => return Err("Tipo fuera del StackMapTable admitido".into()),
            }))
        })
        .collect()
}

fn stack_maps(
    body: &CodeData<'_>,
    blocks: &[BasicBlock<'_, '_>],
    layout: &[LocalType],
) -> Result<Vec<Option<u16>>> {
    let mut attributes = body.attributes.iter().filter_map(|attr| match &attr.data {
        AttributeData::StackMapTable(table) => Some(table),
        _ => None,
    });
    let table = attributes
        .next()
        .ok_or("Falta StackMapTable de la búsqueda")?;
    if attributes.next().is_some() {
        return Err("StackMapTable duplicado".into());
    }
    let mut declarations = vec![None; blocks.len()];
    let mut locals = vec![Some(LocalType::Position), Some(LocalType::Level)];
    let mut offset_plus_one = 0;
    for entry in table {
        let delta = match entry {
            StackMapEntry::Same { offset_delta } => *offset_delta,
            StackMapEntry::FullFrame {
                offset_delta,
                locals: values,
                stack,
            } if stack.is_empty() => {
                locals = declared_locals(values)?;
                *offset_delta
            }
            StackMapEntry::Append {
                offset_delta,
                locals: values,
            } => {
                locals.extend(declared_locals(values)?);
                *offset_delta
            }
            StackMapEntry::Chop {
                offset_delta,
                chop_count,
            } => {
                let length = locals
                    .len()
                    .checked_sub(usize::from(*chop_count))
                    .ok_or("Chop inválido en StackMapTable")?;
                locals.truncate(length);
                *offset_delta
            }
            _ => return Err("El perfil exige pila vacía en StackMapTable".into()),
        };
        let offset = offset_plus_one + usize::from(delta);
        offset_plus_one = offset + 1;
        let index = blocks
            .binary_search_by_key(&offset, |block| block.code[0].0)
            .map_err(|_| {
                format!("bytecode @{offset}: StackMapTable fuera del inicio de un bloque")
            })?;
        if locals.len() > layout.len() {
            return Err(format!("bytecode @{offset}: demasiados locales en StackMapTable").into());
        }
        let mut mask = 0;
        for (slot, (declared, expected)) in locals.iter().zip(layout).enumerate() {
            if let Some(declared) = declared {
                if declared != expected {
                    return Err(format!(
                        "bytecode @{offset}: tipo del local {slot} distinto del StackMapTable"
                    )
                    .into());
                }
                mask |= 1 << slot;
            }
        }
        declarations[index] = Some(mask);
    }
    for block in blocks {
        if block
            .code
            .last()
            .is_some_and(|(_, op)| branch(op).is_some())
            && let Some(target) = block.next[0]
            && target != 0
            && declarations[target].is_none()
        {
            return Err(format!(
                "bytecode @{}: salto sin StackMapTable",
                blocks[target].code[0].0
            )
            .into());
        }
    }
    Ok(declarations)
}

fn verify_locals(
    blocks: &[BasicBlock<'_, '_>],
    local_count: usize,
    declarations: &[Option<u16>],
) -> Result<()> {
    // A bit survives a merge only when every incoming path has initialized that local.
    let mut initialized = vec![None; blocks.len()];
    initialized[0] = Some(0b11_u16);
    let mut queue = vec![0];
    while let Some(index) = queue.pop() {
        let Some(mut state) = initialized[index] else {
            unreachable!()
        };
        if let Some(declared) = declarations[index] {
            if declared & !state != 0 {
                let offset = blocks[index].code[0].0;
                return Err(format!(
                    "bytecode @{offset}: StackMapTable declara un local sin inicializar"
                )
                .into());
            }
            state = declared;
        }
        for (offset, opcode) in blocks[index].code {
            let (slot, read) = match *opcode {
                Opcode::Aload(slot) | Opcode::Iload(slot) | Opcode::Iinc(slot, _) => (slot, true),
                Opcode::Astore(slot) | Opcode::Istore(slot) => (slot, false),
                _ => continue,
            };
            if usize::from(slot) >= local_count {
                return Err(format!("bytecode @{offset}: local {slot} fuera del perfil").into());
            }
            let bit = 1 << slot;
            if read && state & bit == 0 {
                return Err(format!("bytecode @{offset}: local {slot} sin inicializar").into());
            }
            state |= bit;
        }
        for next in blocks[index].next.into_iter().flatten() {
            let next_state = initialized[next].map_or(state, |existing| existing & state);
            if initialized[next] != Some(next_state) {
                initialized[next] = Some(next_state);
                queue.push(next);
            }
        }
    }
    if initialized.iter().any(Option::is_none) {
        return Err("La búsqueda AOT contiene bloques inalcanzables".into());
    }
    Ok(())
}

fn compile(
    object: &mut ObjectModule,
    symbol: &str,
    method: &MethodInfo<'_>,
    palette: &(Vec<String>, usize),
    predicate: Option<cranelift_module::FuncId>,
) -> Result<cranelift_module::FuncId> {
    compile_method(object, symbol, method, palette, predicate)
        .map_err(|error| format!("{}.{}: {error}", bytecode::CLASS, method.name).into())
}

fn compile_method(
    object: &mut ObjectModule,
    symbol: &str,
    method: &MethodInfo<'_>,
    palette: &(Vec<String>, usize),
    predicate: Option<cranelift_module::FuncId>,
) -> Result<cranelift_module::FuncId> {
    let search = predicate.is_some();
    let body = bytecode::code_body(method)?;
    let code = body
        .bytecode
        .as_ref()
        .ok_or("Falta bytecode decodificado")?;
    let flow = flow(&code.opcodes)?;
    let layout = if search {
        SEARCH_LOCALS.as_slice()
    } else {
        CHECK_LOCALS.as_slice()
    };
    if usize::from(body.max_locals) != layout.len() {
        return Err("Variables locales fuera del perfil".into());
    }
    let declarations = stack_maps(body, &flow, layout)?;
    verify_locals(&flow, layout.len(), &declarations)?;

    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut signature = object.make_signature();
    signature
        .params
        .extend([pointer, pointer, types::I32, types::I32, types::I32].map(AbiParam::new));
    signature.returns.push(AbiParam::new(types::I32));
    if search {
        signature.params.push(AbiParam::new(pointer));
    }
    let linkage = if search {
        Linkage::Export
    } else {
        Linkage::Local
    };
    let id = object.declare_function(symbol, linkage, &signature)?;
    let mut context = object.make_context();
    context.func.signature = signature;
    context.func.name = UserFuncName::user(0, id.as_u32());
    let predicate = predicate.map(|id| object.declare_func_in_func(id, &mut context.func));
    let mut read_signature = object.make_signature();
    read_signature
        .params
        .extend([pointer, types::I32, types::I32, types::I32].map(AbiParam::new));
    read_signature.returns.push(AbiParam::new(types::I32));

    let mut frontend = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut context.func, &mut frontend);
    let start = builder.create_block();
    let error = builder.create_block();
    let error_status = builder.append_block_param(error, types::I32);
    let blocks: Vec<_> = flow.iter().map(|_| builder.create_block()).collect();
    builder.append_block_params_for_function_params(start);
    builder.switch_to_block(start);
    let parameters = builder.block_params(start).to_vec();
    let read_signature = builder.import_signature(read_signature);
    let budget = builder.declare_var(types::I32);
    let initial_budget = builder
        .ins()
        .iconst(types::I32, if search { 16_384 } else { 64 });
    builder.def_var(budget, initial_budget);
    let budget_error = builder.ins().iconst(types::I32, -2);
    let locals: Vec<_> = layout
        .iter()
        .map(|local| match local {
            LocalType::Position => Slot::Position([0; 3].map(|_| builder.declare_var(types::I32))),
            LocalType::Level => Slot::Level,
            LocalType::Int => Slot::Int(builder.declare_var(types::I32)),
            LocalType::Description => Slot::Description(builder.declare_var(types::I32)),
        })
        .collect();
    if let Slot::Position(origin) = locals[0] {
        for (var, value) in origin.into_iter().zip(&parameters[2..5]) {
            builder.def_var(var, *value);
        }
    }
    builder.ins().jump(blocks[0], &[]);

    let mut lower = Lower {
        builder: &mut builder,
        locals: &locals,
        stack: Vec::new(),
        error,
        world: parameters[0],
        read: parameters[1],
        read_signature,
        predicate,
        output: parameters.get(5).copied(),
        palette,
    };
    for (block, basic) in blocks.iter().zip(&flow) {
        lower.builder.switch_to_block(*block);
        let fuel = lower.builder.use_var(budget);
        let exhausted = lower.builder.ins().icmp_imm_s(IntCC::Equal, fuel, 0);
        let proceed = lower.builder.create_block();
        lower
            .builder
            .ins()
            .brif(exhausted, error, &[budget_error.into()], proceed, &[]);
        lower.builder.switch_to_block(proceed);
        let remaining = lower.builder.ins().iadd_imm_s(fuel, -1);
        lower.builder.def_var(budget, remaining);

        for (offset, opcode) in basic.code {
            lower
                .step(
                    *offset,
                    opcode,
                    basic.next.map(|next| next.map(|i| blocks[i])),
                )
                .map_err(|error| format!("bytecode @{offset}: {error}"))?;
            if lower.stack.len() > usize::from(body.max_stack) {
                return Err(format!("bytecode @{offset}: se supera max_stack").into());
            }
        }
        lower.empty_stack()?;
        let (_, last) = basic.code.last().ok_or("Bloque sin instrucciones")?;
        if branch(last).is_none() && !is_return(last) {
            let next = basic.next[0].ok_or("Bloque sin continuación")?;
            lower.builder.ins().jump(blocks[next], &[]);
        }
    }
    builder.switch_to_block(error);
    builder.ins().return_(&[error_status]);
    builder.seal_all_blocks();
    builder.finalize(config);
    object.define_function(id, &mut context)?;
    Ok(id)
}

struct Lower<'a, 'b> {
    builder: &'a mut FunctionBuilder<'b>,
    locals: &'a [Slot],
    stack: Vec<StackValue>,
    error: ClifBlock,
    world: Value,
    read: Value,
    read_signature: SigRef,
    predicate: Option<FuncRef>,
    output: Option<Value>,
    palette: &'a (Vec<String>, usize),
}

impl Lower<'_, '_> {
    fn step(
        &mut self,
        offset: usize,
        opcode: &Opcode<'_>,
        next: [Option<ClifBlock>; 2],
    ) -> Result<()> {
        use Opcode::*;
        if let Some((_, kind)) = branch(opcode) {
            return self.terminate_branch(kind, next);
        }
        let value = match opcode {
            Nop => return Ok(()),
            IconstM1 => self.constant(-1),
            Iconst0 => self.constant(0),
            Iconst1 => self.constant(1),
            Iconst2 => self.constant(2),
            Iconst3 => self.constant(3),
            Iconst4 => self.constant(4),
            Iconst5 => self.constant(5),
            Bipush(n) => self.constant(i64::from(*n)),
            Sipush(n) => self.constant(i64::from(*n)),
            Iload(slot) => self.load(*slot, true)?,
            Aload(slot) => self.load(*slot, false)?,
            Istore(slot) => return self.store(*slot, true),
            Astore(slot) => return self.store(*slot, false),
            Iinc(slot, delta) => {
                let Slot::Int(var) = self.slot(*slot)? else {
                    return Err("iinc requiere un entero".into());
                };
                let value = self.builder.use_var(var);
                let updated = self.builder.ins().iadd_imm_s(value, i64::from(*delta));
                self.builder.def_var(var, updated);
                return Ok(());
            }
            Iadd | Isub => {
                let right = self.integer()?;
                let left = self.integer()?;
                StackValue::Int(match opcode {
                    Iadd => self.builder.ins().iadd(left, right),
                    _ => self.builder.ins().isub(left, right),
                })
            }
            Ineg => {
                let value = self.integer()?;
                StackValue::Int(self.builder.ins().ineg(value))
            }
            New(name) if name == BLOCK_POS => StackValue::NewPosition(offset),
            Dup => match self.stack.last() {
                Some(value @ StackValue::NewPosition(_)) => *value,
                _ => return Err("dup requiere un BlockPos sin inicializar".into()),
            },
            Invokespecial(member) if matches_call(member, BLOCK_POS, "<init>", "(III)V") => {
                let z = self.integer()?;
                let y = self.integer()?;
                let x = self.integer()?;
                match (self.pop()?, self.pop()?) {
                    (StackValue::NewPosition(a), StackValue::NewPosition(b))
                        if a == b
                            && !self
                                .stack
                                .iter()
                                .any(|v| matches!(v, StackValue::NewPosition(n) if *n == a)) =>
                    {
                        StackValue::Position([x, y, z])
                    }
                    _ => {
                        return Err(
                            "El constructor debe completar el BlockPos recién duplicado".into()
                        );
                    }
                }
            }
            Invokestatic(member) => self.static_call(member)?,
            Invokevirtual(member) => self.virtual_call(member)?,
            Invokeinterface(member, 2)
                if matches_call(member, "java/util/Set", "contains", "(Ljava/lang/Object;)Z") =>
            {
                let StackValue::Description(id) = self.pop()? else {
                    return Err("La búsqueda requiere una descripción de bloque".into());
                };
                if !matches!(self.pop()?, StackValue::Set) {
                    return Err("Falta el conjunto de bloques peligrosos".into());
                }
                let shifted = self.builder.ins().iadd_imm_s(id, -1);
                let present = self.builder.ins().icmp_imm_s(
                    IntCC::UnsignedLessThan,
                    shifted,
                    self.palette.1 as i64,
                );
                StackValue::Int(self.builder.ins().uextend(types::I32, present))
            }
            Getstatic(member)
                if matches_call(
                    member,
                    bytecode::CLASS,
                    "unsafeCollisionFreeBlocks",
                    "Ljava/util/Set;",
                ) =>
            {
                StackValue::Set
            }
            opcode if string_literal(opcode).is_some() => {
                let name = string_literal(opcode)
                    .and_then(|name| name.strip_prefix(DESCRIPTIONS))
                    .ok_or("Descripción literal fuera del perfil")?;
                let index = self
                    .palette
                    .0
                    .iter()
                    .position(|entry| entry == name)
                    .ok_or("Descripción literal ausente de la tabla")?;
                StackValue::Literal(self.builder.ins().iconst(types::I32, (index + 1) as i64))
            }
            Ireturn if self.output.is_none() => {
                let value = self.integer()?;
                self.empty_stack()?;
                let boolean = self.builder.ins().band_imm_u(value, 1);
                self.builder.ins().return_(&[boolean]);
                return Ok(());
            }
            Areturn if self.output.is_some() => {
                let StackValue::Optional(found) = self.pop()? else {
                    return Err("Se esperaba Optional<BlockPos>".into());
                };
                self.empty_stack()?;
                if let Some(coords) = found {
                    let output = self.output.ok_or("Falta la salida de posición")?;
                    for (value, offset) in coords.into_iter().zip([0, 4, 8]) {
                        self.builder
                            .ins()
                            .store(MemFlagsData::new(), value, output, offset);
                    }
                }
                let status = self
                    .builder
                    .ins()
                    .iconst(types::I32, i64::from(found.is_some()));
                self.builder.ins().return_(&[status]);
                return Ok(());
            }
            _ => return Err(format!("{opcode:?} fuera del perfil de búsqueda").into()),
        };
        self.stack.push(value);
        Ok(())
    }

    fn static_call(&mut self, member: &MemberRef<'_>) -> Result<StackValue> {
        if matches_call(
            member,
            "java/util/Optional",
            "of",
            "(Ljava/lang/Object;)Ljava/util/Optional;",
        ) {
            return Ok(StackValue::Optional(Some(self.position()?)));
        }
        if matches_call(
            member,
            "java/util/Optional",
            "empty",
            "()Ljava/util/Optional;",
        ) {
            return Ok(StackValue::Optional(None));
        }
        if matches_call(member, bytecode::CLASS, CHECK, CHECK_DESCRIPTOR) {
            let callee = self.predicate.ok_or("Llamada recursiva a isBlockPosSafe")?;
            self.level()?;
            let [x, y, z] = self.position()?;
            let call = self
                .builder
                .ins()
                .call(callee, &[self.world, self.read, x, y, z]);
            let status = self.builder.inst_results(call)[0];
            self.require_status(status);
            return Ok(StackValue::Int(status));
        }
        Err(format!("Llamada estática fuera del perfil: {member:?}").into())
    }

    fn virtual_call(&mut self, member: &MemberRef<'_>) -> Result<StackValue> {
        let name = member.name_and_type.name.as_ref();
        if member.class_name == BLOCK_POS && member.name_and_type.descriptor == "()I" {
            let axis = match name {
                "getX" => 0,
                "getY" => 1,
                "getZ" => 2,
                _ => return Err("Acceso a BlockPos fuera del perfil".into()),
            };
            return Ok(StackValue::Int(self.position()?[axis]));
        }
        if matches_call(
            member,
            LEVEL,
            "getBlockState",
            "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;",
        ) {
            let [x, y, z] = self.position()?;
            self.level()?;
            let call = self.builder.ins().call_indirect(
                self.read_signature,
                self.read,
                &[self.world, x, y, z],
            );
            let state = self.builder.inst_results(call)[0];
            self.require_status(state);
            return Ok(StackValue::State {
                position: [x, y, z],
                packed: state,
            });
        }
        if matches_call(
            member,
            BLOCK_STATE,
            "getBlock",
            "()Lnet/minecraft/world/level/block/Block;",
        ) && let StackValue::State { packed, .. } = self.pop()?
        {
            return Ok(StackValue::Block(packed));
        }
        if matches_call(member, BLOCK, "getDescriptionId", "()Ljava/lang/String;")
            && let StackValue::Block(block) = self.pop()?
        {
            return Ok(StackValue::Description(
                self.builder.ins().ushr_imm_u(block, 1),
            ));
        }
        if matches_call(
            member,
            BLOCK_STATE,
            "getCollisionShape",
            "(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;",
        ) {
            let position = self.position()?;
            self.level()?;
            if let StackValue::State {
                position: sampled_at,
                packed,
            } = self.pop()?
            {
                let [x, y, z] = std::array::from_fn(|i| {
                    self.builder
                        .ins()
                        .icmp(IntCC::Equal, position[i], sampled_at[i])
                });
                let xy = self.builder.ins().band(x, y);
                let same = self.builder.ins().band(xy, z);
                let invalid = self.builder.ins().iconst(types::I32, -4);
                let proceed = self.builder.create_block();
                self.builder
                    .ins()
                    .brif(same, proceed, &[], self.error, &[invalid.into()]);
                self.builder.switch_to_block(proceed);
                return Ok(StackValue::Shape(packed));
            }
            return Err("La forma de colisión debe usar la posición consultada".into());
        }
        if matches_call(member, SHAPE, "isEmpty", "()Z")
            && let StackValue::Shape(shape) = self.pop()?
        {
            return Ok(StackValue::Int(self.builder.ins().band_imm_u(shape, 1)));
        }
        if matches_call(
            member,
            "java/lang/String",
            "equals",
            "(Ljava/lang/Object;)Z",
        ) && let (StackValue::Literal(literal), StackValue::Description(description)) =
            (self.pop()?, self.pop()?)
        {
            let equal = self.builder.ins().icmp(IntCC::Equal, description, literal);
            return Ok(StackValue::Int(
                self.builder.ins().uextend(types::I32, equal),
            ));
        }
        Err(format!("Llamada virtual o pila fuera del perfil: {member:?}").into())
    }

    fn require_status(&mut self, value: Value) {
        let failed = self
            .builder
            .ins()
            .icmp_imm_s(IntCC::SignedLessThan, value, 0);
        let proceed = self.builder.create_block();
        self.builder
            .ins()
            .brif(failed, self.error, &[value.into()], proceed, &[]);
        self.builder.switch_to_block(proceed);
    }

    fn terminate_branch(&mut self, kind: Branch, next: [Option<ClifBlock>; 2]) -> Result<()> {
        let target = next[0].ok_or("Salto sin destino")?;
        let test = match kind {
            Branch::Goto => {
                self.empty_stack()?;
                self.builder.ins().jump(target, &[]);
                return Ok(());
            }
            Branch::Zero(compare) => {
                let value = self.integer()?;
                self.builder.ins().icmp_imm_s(compare, value, 0)
            }
            Branch::Compare(compare) => {
                let right = self.integer()?;
                let left = self.integer()?;
                self.builder.ins().icmp(compare, left, right)
            }
        };
        self.empty_stack()?;
        self.builder.ins().brif(
            test,
            target,
            &[],
            next[1].ok_or("Rama sin continuación")?,
            &[],
        );
        Ok(())
    }

    fn slot(&self, slot: u16) -> Result<Slot> {
        self.locals
            .get(usize::from(slot))
            .copied()
            .ok_or_else(|| "Local fuera del perfil".into())
    }

    fn load(&mut self, slot: u16, integer: bool) -> Result<StackValue> {
        Ok(match (self.slot(slot)?, integer) {
            (Slot::Int(var), true) => StackValue::Int(self.builder.use_var(var)),
            (Slot::Description(var), false) => StackValue::Description(self.builder.use_var(var)),
            (Slot::Position(vars), false) => {
                StackValue::Position(vars.map(|var| self.builder.use_var(var)))
            }
            (Slot::Level, false) => StackValue::Level,
            _ => return Err("Tipo de lectura de local incompatible".into()),
        })
    }

    fn store(&mut self, slot: u16, integer: bool) -> Result<()> {
        match (self.slot(slot)?, integer, self.pop()?) {
            (Slot::Int(var), true, StackValue::Int(value))
            | (Slot::Description(var), false, StackValue::Description(value)) => {
                self.builder.def_var(var, value)
            }
            (Slot::Position(vars), false, StackValue::Position(values)) => {
                for (var, value) in vars.into_iter().zip(values) {
                    self.builder.def_var(var, value);
                }
            }
            (Slot::Level, false, StackValue::Level) => {}
            _ => return Err("Tipo de escritura de local incompatible".into()),
        }
        Ok(())
    }

    fn pop(&mut self) -> Result<StackValue> {
        self.stack.pop().ok_or_else(|| "Pila vacía".into())
    }

    fn integer(&mut self) -> Result<Value> {
        match self.pop()? {
            StackValue::Int(value) => Ok(value),
            _ => Err("Se esperaba un entero Java".into()),
        }
    }

    fn constant(&mut self, value: i64) -> StackValue {
        StackValue::Int(self.builder.ins().iconst(types::I32, value))
    }

    fn position(&mut self) -> Result<[Value; 3]> {
        match self.pop()? {
            StackValue::Position(position) => Ok(position),
            _ => Err("Se esperaba BlockPos".into()),
        }
    }

    fn level(&mut self) -> Result<()> {
        match self.pop()? {
            StackValue::Level => Ok(()),
            _ => Err("Se esperaba ServerLevel".into()),
        }
    }

    fn empty_stack(&self) -> Result<()> {
        if self.stack.is_empty() {
            Ok(())
        } else {
            Err("El perfil requiere una pila vacía entre bloques".into())
        }
    }
}

fn matches_call(member: &MemberRef<'_>, owner: &str, name: &str, descriptor: &str) -> bool {
    bytecode::matches_member(member, owner, descriptor) && member.name_and_type.name == name
}
