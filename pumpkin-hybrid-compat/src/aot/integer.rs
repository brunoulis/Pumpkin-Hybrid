use super::{bytecode, flow::Instruction};
use crate::Result;
use cafebabe::bytecode::Opcode;
use cranelift_codegen::ir::{InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

#[derive(Clone, Copy)]
pub(super) enum Operand {
    Long(Value),
    PositiveLong(Value),
    WidenedInt(Value),
    WidenedPositiveInt(Value),
}

impl Operand {
    fn is_long(self) -> bool {
        matches!(self, Self::Long(_) | Self::PositiveLong(_))
    }

    fn long(self) -> Option<Value> {
        match self {
            Self::Long(value) | Self::PositiveLong(value) => Some(value),
            _ => None,
        }
    }
}

/// A straight-line expression with longs and int inputs already widened by
/// the host ABI. Int inputs must pass through Java's i2l before use as longs.
pub(super) struct LongExpression {
    locals: [Option<Operand>; 16],
    stack: Vec<Operand>,
}

impl LongExpression {
    pub(super) fn new(locals: &[(usize, Operand)]) -> Self {
        let mut expression = Self {
            locals: [None; 16],
            stack: Vec::new(),
        };
        for &(slot, operand) in locals {
            expression.locals[slot] = Some(operand);
        }
        expression
    }

    pub(super) fn push(&mut self, operand: Operand) {
        self.stack.push(operand);
    }

    pub(super) fn lower(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        code: &[Instruction<'_>],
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
                Ladd | Lsub | Ldiv | Invokestatic(_) => {
                    let rhs = self.stack.pop().ok_or_else(invalid)?;
                    let right = rhs.long().ok_or_else(invalid)?;
                    let left = self
                        .stack
                        .pop()
                        .and_then(Operand::long)
                        .ok_or_else(invalid)?;
                    let value = match opcode {
                        Ladd => builder.ins().iadd(left, right),
                        Lsub => builder.ins().isub(left, right),
                        // A positive divisor excludes both Java's divide-by-zero
                        // exception and the native MIN / -1 overflow trap.
                        Ldiv if matches!(rhs, Operand::PositiveLong(_)) => {
                            builder.ins().sdiv(left, right)
                        }
                        Ldiv => {
                            return Err(format!(
                                "bytecode @{offset}: ldiv requiere divisor positivo comprobado"
                            )
                            .into());
                        }
                        Invokestatic(member)
                            if bytecode::matches_member(member, "java/lang/Math", "(JJ)J")
                                && member.name_and_type.name == "min" =>
                        {
                            builder.ins().smin(left, right)
                        }
                        _ => {
                            return Err(format!(
                                "bytecode @{offset}: llamada fuera del perfil entero"
                            )
                            .into());
                        }
                    };
                    self.push(Operand::Long(value));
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

    pub(super) fn result(self, offset: usize) -> Result<Value> {
        if let [operand] = self.stack.as_slice()
            && let Some(value) = operand.long()
        {
            return Ok(value);
        }
        Err(format!("bytecode @{offset}: se esperaba un long en la pila").into())
    }
}
