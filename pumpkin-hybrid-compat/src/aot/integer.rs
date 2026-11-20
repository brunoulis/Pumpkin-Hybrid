use super::{bytecode, flow::Instruction};
use crate::Result;
use cafebabe::{
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable},
};
use cranelift_codegen::ir::{InstBuilder, MemFlagsData, Value, types};
use cranelift_frontend::FunctionBuilder;

pub(super) fn int_literal(opcode: &Opcode<'_>) -> Option<i32> {
    Some(match opcode {
        Opcode::IconstM1 => -1,
        Opcode::Iconst0 => 0,
        Opcode::Iconst1 => 1,
        Opcode::Iconst2 => 2,
        Opcode::Iconst3 => 3,
        Opcode::Iconst4 => 4,
        Opcode::Iconst5 => 5,
        Opcode::Bipush(value) => i32::from(*value),
        Opcode::Sipush(value) => i32::from(*value),
        Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::Integer(value)))
        | Opcode::LdcW(Loadable::LiteralConstant(LiteralConstant::Integer(value))) => *value,
        _ => return None,
    })
}

#[derive(Clone, Copy)]
enum BinaryInt {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
}

enum IntNode {
    Argument(i32),
    Constant(i32),
    Negate(usize),
    Binary(BinaryInt, usize, usize),
}

/// A verified straight-line JVM int expression; indices refer to earlier nodes.
pub(super) struct IntProgram {
    nodes: Vec<IntNode>,
    locals: Vec<Option<usize>>,
}

impl IntProgram {
    pub(super) fn new(locals: u16) -> Self {
        Self {
            nodes: Vec::new(),
            locals: vec![None; usize::from(locals)],
        }
    }

    fn append(&mut self, node: IntNode) -> usize {
        let index = self.nodes.len();
        self.nodes.push(node);
        index
    }

    pub(super) fn translate(
        &mut self,
        mut code: &[Instruction<'_>],
        stack_limit: u16,
        argument_read: impl Fn(&[Instruction<'_>]) -> Option<usize>,
    ) -> Result<Vec<usize>> {
        let mut stack = Vec::new();
        while let Some(((offset, opcode), rest)) = code.split_first() {
            let invalid =
                || format!("bytecode @{offset}: operación o local fuera del perfil de enteros");
            let read_local = |slot: u16| {
                self.locals
                    .get(usize::from(slot))
                    .copied()
                    .flatten()
                    .ok_or_else(invalid)
            };
            let mut value = None;
            if let Some(index) = argument_read(code) {
                if stack.len() + 2 > usize::from(stack_limit) {
                    return Err(invalid().into());
                }
                let offset = i32::try_from(index * size_of::<i32>())?;
                value = Some(self.append(IntNode::Argument(offset)));
                code = &code[3..];
            } else {
                code = rest;
                match opcode {
                    Opcode::Iload(slot) => value = Some(read_local(*slot)?),
                    Opcode::Istore(slot) if *slot > 0 => {
                        let local = self
                            .locals
                            .get_mut(usize::from(*slot))
                            .ok_or_else(invalid)?;
                        *local = Some(stack.pop().ok_or_else(invalid)?);
                    }
                    Opcode::Iinc(slot, amount) => {
                        let left = read_local(*slot)?;
                        let right = self.append(IntNode::Constant(i32::from(*amount)));
                        self.locals[usize::from(*slot)] =
                            Some(self.append(IntNode::Binary(BinaryInt::Add, left, right)));
                    }
                    Opcode::Ineg => {
                        let input = stack.pop().ok_or_else(invalid)?;
                        value = Some(self.append(IntNode::Negate(input)));
                    }
                    _ => {
                        if let Some(constant) = int_literal(opcode) {
                            value = Some(self.append(IntNode::Constant(constant)));
                        } else {
                            let op = match opcode {
                                Opcode::Iadd => BinaryInt::Add,
                                Opcode::Isub => BinaryInt::Sub,
                                Opcode::Imul => BinaryInt::Mul,
                                Opcode::Iand => BinaryInt::And,
                                Opcode::Ior => BinaryInt::Or,
                                Opcode::Ixor => BinaryInt::Xor,
                                _ => return Err(invalid().into()),
                            };
                            let right = stack.pop().ok_or_else(invalid)?;
                            let left = stack.pop().ok_or_else(invalid)?;
                            value = Some(self.append(IntNode::Binary(op, left, right)));
                        }
                    }
                }
            }
            stack.extend(value);
            if stack.len() > usize::from(stack_limit) {
                return Err(invalid().into());
            }
        }
        Ok(stack)
    }

    pub(super) fn emit(&self, builder: &mut FunctionBuilder<'_>, arguments: Value) -> Vec<Value> {
        let mut values = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let value = match *node {
                IntNode::Argument(offset) => {
                    builder
                        .ins()
                        .load(types::I32, MemFlagsData::new(), arguments, offset)
                }
                IntNode::Constant(value) => builder.ins().iconst(types::I32, i64::from(value)),
                IntNode::Negate(input) => builder.ins().ineg(values[input]),
                IntNode::Binary(op, left, right) => {
                    let (left, right) = (values[left], values[right]);
                    match op {
                        BinaryInt::Add => builder.ins().iadd(left, right),
                        BinaryInt::Sub => builder.ins().isub(left, right),
                        BinaryInt::Mul => builder.ins().imul(left, right),
                        BinaryInt::And => builder.ins().band(left, right),
                        BinaryInt::Or => builder.ins().bor(left, right),
                        BinaryInt::Xor => builder.ins().bxor(left, right),
                    }
                }
            };
            values.push(value);
        }
        values
    }
}

#[derive(Clone, Copy)]
pub(super) enum Operand<T = Value> {
    Long(T),
    PositiveLong(T),
    WidenedInt(T),
    WidenedPositiveInt(T),
}

impl<T: Copy> Operand<T> {
    fn is_long(self) -> bool {
        matches!(self, Self::Long(_) | Self::PositiveLong(_))
    }

    fn long(self) -> Option<T> {
        match self {
            Self::Long(value) | Self::PositiveLong(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum LongOperation<T> {
    Constant(i64),
    Add(T, T),
    Subtract(T, T),
    Divide(T, T),
    Remainder(T, T),
    Minimum(T, T),
}

impl<T> LongOperation<T> {
    pub(super) fn emit(
        self,
        builder: &mut FunctionBuilder<'_>,
        value: impl Fn(T) -> Value,
    ) -> Value {
        match self {
            Self::Constant(number) => builder.ins().iconst(types::I64, number),
            Self::Add(left, right) => builder.ins().iadd(value(left), value(right)),
            Self::Subtract(left, right) => builder.ins().isub(value(left), value(right)),
            Self::Divide(left, right) => builder.ins().sdiv(value(left), value(right)),
            Self::Remainder(left, right) => builder.ins().srem(value(left), value(right)),
            Self::Minimum(left, right) => builder.ins().smin(value(left), value(right)),
        }
    }
}

/// A straight-line expression with longs and int inputs already widened by
/// the host ABI. Int inputs must pass through Java's i2l before use as longs.
pub(super) struct LongExpression<T = Value> {
    locals: [Option<Operand<T>>; 16],
    stack: Vec<Operand<T>>,
}

impl LongExpression {
    pub(super) fn lower(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        code: &[Instruction<'_>],
    ) -> Result<()> {
        self.lower_with(code, |operation| operation.emit(builder, |value| value))
    }
}

impl<T: Copy> LongExpression<T> {
    pub(super) fn new(locals: &[(usize, Operand<T>)]) -> Self {
        let mut expression = Self {
            locals: [None; 16],
            stack: Vec::new(),
        };
        for &(slot, operand) in locals {
            expression.locals[slot] = Some(operand);
        }
        expression
    }

    pub(super) fn push(&mut self, operand: Operand<T>) {
        self.stack.push(operand);
    }

    pub(super) fn lower_with(
        &mut self,
        code: &[Instruction<'_>],
        mut emit: impl FnMut(LongOperation<T>) -> T,
    ) -> Result<()> {
        use Opcode::*;

        for (offset, opcode) in code {
            let invalid = || format!("bytecode @{offset}: operando o local incompatible");
            match *opcode {
                Iload(slot) | Lload(slot) => {
                    let operand = self
                        .locals
                        .get(usize::from(slot))
                        .copied()
                        .flatten()
                        .filter(|value| value.is_long() == matches!(opcode, Lload(_)))
                        .ok_or_else(invalid)?;
                    self.push(operand);
                }
                Lstore(slot) => {
                    let slot = usize::from(slot);
                    let operand = self
                        .stack
                        .pop()
                        .filter(|value| value.is_long())
                        .ok_or_else(invalid)?;
                    if slot + 1 >= self.locals.len() {
                        return Err(invalid().into());
                    }
                    if slot > 0 && self.locals[slot - 1].is_some_and(Operand::is_long) {
                        self.locals[slot - 1] = None;
                    }
                    self.locals[slot] = Some(operand);
                    self.locals[slot + 1] = None;
                }
                I2l => {
                    let operand = match self.stack.pop() {
                        Some(Operand::WidenedInt(value)) => Operand::Long(value),
                        Some(Operand::WidenedPositiveInt(value)) => Operand::PositiveLong(value),
                        _ => return Err(invalid().into()),
                    };
                    self.push(operand);
                }
                Lconst0 | Lconst1 | Ldc2W(Loadable::LiteralConstant(LiteralConstant::Long(_))) => {
                    let number = match opcode {
                        Lconst0 => 0,
                        Lconst1 => 1,
                        Ldc2W(Loadable::LiteralConstant(LiteralConstant::Long(number))) => *number,
                        _ => unreachable!(),
                    };
                    let value = emit(LongOperation::Constant(number));
                    self.push(if number > 0 {
                        Operand::PositiveLong(value)
                    } else {
                        Operand::Long(value)
                    });
                }
                Ladd | Lsub | Ldiv | Lrem | Invokestatic(_) => {
                    let rhs = self.stack.pop().ok_or_else(invalid)?;
                    let right = rhs.long().ok_or_else(invalid)?;
                    let left = self
                        .stack
                        .pop()
                        .and_then(Operand::long)
                        .ok_or_else(invalid)?;
                    let operation = match opcode {
                        Ladd => LongOperation::Add(left, right),
                        Lsub => LongOperation::Subtract(left, right),
                        // A positive divisor excludes both Java's divide-by-zero
                        // exception and the native MIN / -1 overflow trap.
                        Ldiv if matches!(rhs, Operand::PositiveLong(_)) => {
                            LongOperation::Divide(left, right)
                        }
                        Lrem if matches!(rhs, Operand::PositiveLong(_)) => {
                            LongOperation::Remainder(left, right)
                        }
                        Ldiv | Lrem => {
                            return Err(format!(
                                "bytecode @{offset}: división o resto requiere divisor positivo comprobado"
                            )
                            .into());
                        }
                        Invokestatic(member)
                            if bytecode::matches_member(member, "java/lang/Math", "(JJ)J")
                                && member.name_and_type.name == "min" =>
                        {
                            LongOperation::Minimum(left, right)
                        }
                        _ => {
                            return Err(format!(
                                "bytecode @{offset}: llamada fuera del perfil entero"
                            )
                            .into());
                        }
                    };
                    self.push(Operand::Long(emit(operation)));
                }
                _ => {
                    return Err(
                        format!("bytecode @{offset}: instrucción fuera del perfil entero").into(),
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn local_long(&self, slot: u16) -> Option<T> {
        self.locals.get(usize::from(slot))?.and_then(Operand::long)
    }

    pub(super) fn stack_is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    pub(super) fn stack_slots(&self) -> usize {
        self.stack
            .iter()
            .map(|operand| if operand.is_long() { 2 } else { 1 })
            .sum()
    }

    pub(super) fn result(self, offset: usize) -> Result<T> {
        if let [operand] = self.stack.as_slice()
            && let Some(value) = operand.long()
        {
            return Ok(value);
        }
        Err(format!("bytecode @{offset}: se esperaba un long en la pila").into())
    }
}
