//! Folded statics: the `static final` primitive fields a class's `<clinit>` computes from known
//! values, worked out at compile time by running that `<clinit>` over them.
//!
//! `BlockPos.<clinit>` builds codecs, which the frontend does not model, and then computes
//! `PACKED_HORIZONTAL_LENGTH = 1 + Mth.log2(Mth.smallestEncompassingPowerOfTwo(30000000))`.
//! Java runs the whole initializer before the first `getstatic`; here the interpreter follows it
//! with every unmodelled value unknown and stops at the first branch on an unknown value, a
//! `throw` or anything it cannot follow. A final field it saw stored keeps that value: Java
//! stores a final static only in its own class's `<clinit>`, once.
//!
//! Only final fields are read back: a call the interpreter cannot follow may change any other
//! static. An array loses its contents when it goes where the interpreter cannot see, and on a
//! call it cannot follow while a static field keeps it, unless only its `<clinit>` may write it.

use cafebabe::bytecode::Opcode;
use cafebabe::constant_pool::{LiteralConstant, Loadable};
use cafebabe::descriptors::FieldType;
use cafebabe::{ClassFile, FieldAccessFlags, MethodAccessFlags};
use std::collections::{HashMap, HashSet};

/// A folded field's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Folded {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
}

/// Steps one top-level initializer may take, callees included.
const BUDGET: u64 = 1_000_000;
/// Nested interpreted calls.
const MAX_DEPTH: usize = 48;

#[derive(Clone, Copy, Debug)]
enum V {
    I(i32),
    J(i64),
    F(f32),
    D(f64),
    /// An array, by index.
    A(usize),
    /// An unknown one-slot value, or any reference the interpreter does not model.
    U,
    /// An unknown `long` or `double`.
    Uw,
}

impl V {
    const fn wide(self) -> bool {
        matches!(self, Self::J(_) | Self::D(_) | Self::Uw)
    }
}

/// The element type of an array the interpreter made, for the narrowing of its stores.
#[derive(Clone, Copy, PartialEq)]
enum Element {
    Boolean,
    Byte,
    Char,
    Short,
    Other,
}

struct Array {
    element: Element,
    values: Vec<V>,
    /// Lost: a call the interpreter could not follow may have changed it.
    lost: bool,
    /// Kept in a static field that code a call may run can change it through.
    held: bool,
}

struct Stop;

struct Folder<'p, 'a> {
    classes: HashMap<&'p str, &'p ClassFile<'a>>,
    finals: HashMap<(String, String), V>,
    seen: HashSet<String>,
    arrays: Vec<Array>,
    steps: u64,
}

/// The folded final primitive statics of `classes`.
pub(super) fn fold<'s>(
    parsed: &[ClassFile<'_>],
    classes: impl IntoIterator<Item = &'s String>,
) -> HashMap<(String, String), Folded> {
    let mut folder = Folder {
        classes: parsed
            .iter()
            .map(|class| (class.this_class.as_ref(), class))
            .collect(),
        finals: HashMap::new(),
        seen: HashSet::new(),
        arrays: Vec::new(),
        steps: 0,
    };
    let mut folded = HashMap::new();
    for class in classes {
        folder.initialize(class);
        let Some(file) = folder.classes.get(class.as_str()) else {
            continue;
        };
        for field in &file.fields {
            if !field
                .access_flags
                .contains(FieldAccessFlags::STATIC | FieldAccessFlags::FINAL)
                || field.descriptor.dimensions != 0
            {
                continue;
            }
            let key = (class.clone(), field.name.to_string());
            let value = match folder.finals.get(&key) {
                Some(V::I(value)) => Folded::Int(*value),
                Some(V::J(value)) => Folded::Long(*value),
                Some(V::F(value)) => Folded::Float(*value),
                Some(V::D(value)) => Folded::Double(*value),
                _ => continue,
            };
            folded.insert(key, value);
        }
    }
    folded
}

/// The number of argument values and whether the result is wide, void or one slot.
fn signature(descriptor: &str) -> Option<(Vec<bool>, Option<bool>)> {
    let (parameters, result) = descriptor.strip_prefix('(')?.split_once(')')?;
    let mut wide = Vec::new();
    let mut bytes = parameters.bytes();
    while let Some(byte) = bytes.next() {
        let mut byte = byte;
        let mut array = false;
        while byte == b'[' {
            array = true;
            byte = bytes.next()?;
        }
        if byte == b'L' {
            bytes.by_ref().find(|&b| b == b';')?;
        }
        wide.push(!array && matches!(byte, b'J' | b'D'));
    }
    let result = match result {
        "V" => None,
        "J" | "D" => Some(true),
        _ => Some(false),
    };
    Some((wide, result))
}

fn unknown(wide: bool) -> V {
    if wide { V::Uw } else { V::U }
}

/// The value Java stores in a field of this type.
fn narrow(field_type: &FieldType<'_>, value: V) -> V {
    match (field_type, value) {
        (FieldType::Boolean, V::I(value)) => V::I(value & 1),
        (FieldType::Byte, V::I(value)) => V::I(i32::from(value as i8)),
        (FieldType::Char, V::I(value)) => V::I(i32::from(value as u16)),
        (FieldType::Short, V::I(value)) => V::I(i32::from(value as i16)),
        _ => value,
    }
}

impl Folder<'_, '_> {
    fn initialize(&mut self, class: &str) {
        let Some(&file) = self.classes.get(class) else {
            return;
        };
        if !self.seen.insert(class.to_owned()) {
            return;
        }
        if let Some(parent) = file.super_class.as_deref() {
            self.initialize(parent);
        }
        for field in &file.fields {
            if !field
                .access_flags
                .contains(FieldAccessFlags::STATIC | FieldAccessFlags::FINAL)
            {
                continue;
            }
            let constant = field
                .attributes
                .iter()
                .find_map(|attribute| match &attribute.data {
                    cafebabe::attributes::AttributeData::ConstantValue(constant) => Some(constant),
                    _ => None,
                });
            let value = match constant {
                Some(LiteralConstant::Integer(value)) => V::I(*value),
                Some(LiteralConstant::Long(value)) => V::J(*value),
                Some(LiteralConstant::Float(value)) => V::F(*value),
                Some(LiteralConstant::Double(value)) => V::D(*value),
                _ => continue,
            };
            self.finals
                .insert((class.to_owned(), field.name.to_string()), value);
        }
        if file.methods.iter().any(|method| method.name == "<clinit>") {
            // Each initializer has its own budget: a long one it triggers does not use it up.
            let steps = std::mem::take(&mut self.steps);
            // An initializer that stops keeps the finals it stored before.
            let _ = self.call(class, "<clinit>", "()V", Vec::new(), 0);
            self.steps = steps;
        }
    }

    /// The static method `name` as Java resolves it from `class`.
    fn find(&self, class: &str, name: &str, descriptor: &str) -> Option<(String, usize)> {
        let mut current = Some(class);
        while let Some(owner) = current {
            let file = self.classes.get(owner)?;
            if let Some(index) = file.methods.iter().position(|method| {
                method.name == name && method.descriptor.to_string() == descriptor
            }) {
                return Some((owner.to_owned(), index));
            }
            current = file.super_class.as_deref();
        }
        None
    }

    /// Marks the arrays in `values` as lost and, for a call it cannot follow, every array a
    /// static field keeps where the code that call may run can change it.
    fn lose(&mut self, values: &[V], call: bool) {
        for value in values {
            if let V::A(index) = value {
                self.arrays[*index].lost = true;
            }
        }
        if call {
            for array in &mut self.arrays {
                array.lost |= array.held;
            }
        }
    }

    /// Whether only `class`'s `<clinit>` may change the array in its static field `name`: the
    /// field is private and no other method of its nest both reads it and stores into an array.
    fn read_only(&self, class: &str, name: &str, private: bool) -> bool {
        let nest = class.split('$').next().unwrap_or(class);
        private
            && self
                .classes
                .iter()
                .filter(|(other, _)| {
                    **other == nest
                        || other
                            .strip_prefix(nest)
                            .is_some_and(|rest| rest.starts_with('$'))
                })
                .flat_map(|(other, file)| file.methods.iter().map(move |method| (*other, method)))
                .filter(|(other, method)| !(*other == class && method.name == "<clinit>"))
                .all(|(_, method)| {
                    let Ok(body) = super::unique_code_body(method) else {
                        return true;
                    };
                    let Some(code) = body.bytecode.as_ref() else {
                        return true;
                    };
                    let reads = code.opcodes.iter().any(|(_, opcode)| {
                        matches!(opcode, Opcode::Getstatic(member)
                            if member.class_name == class && member.name_and_type.name == name)
                    });
                    !reads
                        || !code.opcodes.iter().any(|(_, opcode)| {
                            matches!(
                                opcode,
                                Opcode::Iastore
                                    | Opcode::Lastore
                                    | Opcode::Fastore
                                    | Opcode::Dastore
                                    | Opcode::Bastore
                                    | Opcode::Castore
                                    | Opcode::Sastore
                            )
                        })
                })
    }

    fn call(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        arguments: Vec<V>,
        depth: usize,
    ) -> Result<Option<V>, Stop> {
        let Some((owner, index)) = self.find(class, name, descriptor) else {
            return Err(Stop);
        };
        let file = self.classes[owner.as_str()];
        let method = &file.methods[index];
        if depth > MAX_DEPTH
            || !method.access_flags.contains(MethodAccessFlags::STATIC)
            || method.access_flags.contains(MethodAccessFlags::NATIVE)
        {
            return Err(Stop);
        }
        let body = super::unique_code_body(method).map_err(|_| Stop)?;
        let code = &body.bytecode.as_ref().ok_or(Stop)?.opcodes;
        let mut locals = vec![V::U; usize::from(body.max_locals)];
        let mut slot = 0;
        for argument in arguments {
            *locals.get_mut(slot).ok_or(Stop)? = argument;
            slot += if argument.wide() { 2 } else { 1 };
        }
        self.run(&owner, code, locals, depth)
    }

    #[expect(clippy::too_many_lines)]
    fn run(
        &mut self,
        class: &str,
        code: &[(usize, Opcode<'_>)],
        mut locals: Vec<V>,
        depth: usize,
    ) -> Result<Option<V>, Stop> {
        use Opcode as O;
        use V::{D, F, I, J, U, Uw};
        let mut stack: Vec<V> = Vec::new();
        let mut index = 0;
        macro_rules! pop {
            () => {
                stack.pop().ok_or(Stop)?
            };
        }
        macro_rules! int {
            () => {
                match pop!() {
                    I(value) => Some(value),
                    U => None,
                    _ => return Err(Stop),
                }
            };
        }
        macro_rules! long {
            () => {
                match pop!() {
                    J(value) => Some(value),
                    Uw => None,
                    _ => return Err(Stop),
                }
            };
        }
        macro_rules! float {
            () => {
                match pop!() {
                    F(value) => Some(value),
                    U => None,
                    _ => return Err(Stop),
                }
            };
        }
        macro_rules! double {
            () => {
                match pop!() {
                    D(value) => Some(value),
                    Uw => None,
                    _ => return Err(Stop),
                }
            };
        }
        // A binary operation over two known values, or an unknown result.
        macro_rules! binary {
            ($read:ident, $make:ident, $unknown:expr, |$a:ident, $b:ident| $body:expr) => {{
                let right = $read!();
                let left = $read!();
                stack.push(match (left, right) {
                    (Some($a), Some($b)) => $make($body),
                    _ => $unknown,
                });
            }};
        }
        macro_rules! unary {
            ($read:ident, $make:ident, $unknown:expr, |$a:ident| $body:expr) => {{
                let value = $read!();
                stack.push(match value {
                    Some($a) => $make($body),
                    None => $unknown,
                });
            }};
        }
        loop {
            self.steps += 1;
            if self.steps > BUDGET {
                return Err(Stop);
            }
            let (offset, opcode) = code.get(index).ok_or(Stop)?;
            let mut next = index + 1;
            let jump = |delta: i32| -> Result<usize, Stop> {
                let destination = offset.checked_add_signed(delta as isize).ok_or(Stop)?;
                code.binary_search_by_key(&destination, |step| step.0)
                    .map_err(|_| Stop)
            };
            match opcode {
                O::Nop => {}
                O::AconstNull => stack.push(U),
                O::IconstM1 => stack.push(I(-1)),
                O::Iconst0 => stack.push(I(0)),
                O::Iconst1 => stack.push(I(1)),
                O::Iconst2 => stack.push(I(2)),
                O::Iconst3 => stack.push(I(3)),
                O::Iconst4 => stack.push(I(4)),
                O::Iconst5 => stack.push(I(5)),
                O::Lconst0 => stack.push(J(0)),
                O::Lconst1 => stack.push(J(1)),
                O::Fconst0 => stack.push(F(0.0)),
                O::Fconst1 => stack.push(F(1.0)),
                O::Fconst2 => stack.push(F(2.0)),
                O::Dconst0 => stack.push(D(0.0)),
                O::Dconst1 => stack.push(D(1.0)),
                O::Bipush(value) => stack.push(I(i32::from(*value))),
                O::Sipush(value) => stack.push(I(i32::from(*value))),
                O::Ldc(loadable) | O::LdcW(loadable) | O::Ldc2W(loadable) => {
                    stack.push(match loadable {
                        Loadable::LiteralConstant(LiteralConstant::Integer(value)) => I(*value),
                        Loadable::LiteralConstant(LiteralConstant::Float(value)) => F(*value),
                        Loadable::LiteralConstant(LiteralConstant::Long(value)) => J(*value),
                        Loadable::LiteralConstant(LiteralConstant::Double(value)) => D(*value),
                        _ => U,
                    });
                }
                O::Iload(slot)
                | O::Fload(slot)
                | O::Aload(slot)
                | O::Lload(slot)
                | O::Dload(slot) => {
                    stack.push(*locals.get(usize::from(*slot)).ok_or(Stop)?);
                }
                O::Istore(slot)
                | O::Fstore(slot)
                | O::Astore(slot)
                | O::Lstore(slot)
                | O::Dstore(slot) => {
                    let value = pop!();
                    let slot = usize::from(*slot);
                    *locals.get_mut(slot).ok_or(Stop)? = value;
                    if value.wide() {
                        *locals.get_mut(slot + 1).ok_or(Stop)? = U;
                    }
                }
                O::Iinc(slot, by) => {
                    let local = locals.get_mut(usize::from(*slot)).ok_or(Stop)?;
                    if let I(value) = local {
                        *value = value.wrapping_add(i32::from(*by));
                    }
                }
                O::Pop => {
                    pop!();
                }
                O::Pop2 => {
                    if !pop!().wide() {
                        pop!();
                    }
                }
                O::Dup => {
                    let top = *stack.last().ok_or(Stop)?;
                    stack.push(top);
                }
                O::DupX1 => {
                    let a = pop!();
                    let b = pop!();
                    stack.extend([a, b, a]);
                }
                O::DupX2 => {
                    let a = pop!();
                    let b = pop!();
                    if b.wide() {
                        stack.extend([a, b, a]);
                    } else {
                        let c = pop!();
                        stack.extend([a, c, b, a]);
                    }
                }
                O::Dup2 => {
                    let a = pop!();
                    if a.wide() {
                        stack.extend([a, a]);
                    } else {
                        let b = pop!();
                        stack.extend([b, a, b, a]);
                    }
                }
                O::Dup2X1 => {
                    let a = pop!();
                    if a.wide() {
                        let b = pop!();
                        stack.extend([a, b, a]);
                    } else {
                        let b = pop!();
                        let c = pop!();
                        stack.extend([b, a, c, b, a]);
                    }
                }
                O::Swap => {
                    let a = pop!();
                    let b = pop!();
                    stack.extend([a, b]);
                }
                O::Iadd => binary!(int, I, U, |a, b| a.wrapping_add(b)),
                O::Isub => binary!(int, I, U, |a, b| a.wrapping_sub(b)),
                O::Imul => binary!(int, I, U, |a, b| a.wrapping_mul(b)),
                O::Idiv | O::Irem => {
                    let right = int!();
                    let left = int!();
                    stack.push(match (left, right) {
                        (_, Some(0)) => return Err(Stop),
                        (Some(a), Some(b)) if matches!(opcode, O::Idiv) => I(a.wrapping_div(b)),
                        (Some(a), Some(b)) => I(a.wrapping_rem(b)),
                        _ => U,
                    });
                }
                O::Ineg => unary!(int, I, U, |a| a.wrapping_neg()),
                O::Iand => binary!(int, I, U, |a, b| a & b),
                O::Ior => binary!(int, I, U, |a, b| a | b),
                O::Ixor => binary!(int, I, U, |a, b| a ^ b),
                O::Ishl => binary!(int, I, U, |a, b| a.wrapping_shl(b as u32)),
                O::Ishr => binary!(int, I, U, |a, b| a.wrapping_shr(b as u32)),
                O::Iushr => binary!(int, I, U, |a, b| (a as u32).wrapping_shr(b as u32) as i32),
                O::Ladd => binary!(long, J, Uw, |a, b| a.wrapping_add(b)),
                O::Lsub => binary!(long, J, Uw, |a, b| a.wrapping_sub(b)),
                O::Lmul => binary!(long, J, Uw, |a, b| a.wrapping_mul(b)),
                O::Ldiv | O::Lrem => {
                    let right = long!();
                    let left = long!();
                    stack.push(match (left, right) {
                        (_, Some(0)) => return Err(Stop),
                        (Some(a), Some(b)) if matches!(opcode, O::Ldiv) => J(a.wrapping_div(b)),
                        (Some(a), Some(b)) => J(a.wrapping_rem(b)),
                        _ => Uw,
                    });
                }
                O::Lneg => unary!(long, J, Uw, |a| a.wrapping_neg()),
                O::Land => binary!(long, J, Uw, |a, b| a & b),
                O::Lor => binary!(long, J, Uw, |a, b| a | b),
                O::Lxor => binary!(long, J, Uw, |a, b| a ^ b),
                O::Lshl | O::Lshr | O::Lushr => {
                    let shift = int!();
                    let value = long!();
                    stack.push(match (value, shift) {
                        (Some(a), Some(b)) => J(match opcode {
                            O::Lshl => a.wrapping_shl(b as u32),
                            O::Lshr => a.wrapping_shr(b as u32),
                            _ => (a as u64).wrapping_shr(b as u32) as i64,
                        }),
                        _ => Uw,
                    });
                }
                O::Fadd => binary!(float, F, U, |a, b| a + b),
                O::Fsub => binary!(float, F, U, |a, b| a - b),
                O::Fmul => binary!(float, F, U, |a, b| a * b),
                O::Fdiv => binary!(float, F, U, |a, b| a / b),
                O::Frem => binary!(float, F, U, |a, b| a % b),
                O::Fneg => unary!(float, F, U, |a| -a),
                O::Dadd => binary!(double, D, Uw, |a, b| a + b),
                O::Dsub => binary!(double, D, Uw, |a, b| a - b),
                O::Dmul => binary!(double, D, Uw, |a, b| a * b),
                O::Ddiv => binary!(double, D, Uw, |a, b| a / b),
                O::Drem => binary!(double, D, Uw, |a, b| a % b),
                O::Dneg => unary!(double, D, Uw, |a| -a),
                // Rust's `as` saturates and turns NaN into 0, as Java's conversions do.
                O::I2l => unary!(int, J, Uw, |a| i64::from(a)),
                O::I2f => unary!(int, F, U, |a| a as f32),
                O::I2d => unary!(int, D, Uw, |a| f64::from(a)),
                O::I2b => unary!(int, I, U, |a| i32::from(a as i8)),
                O::I2c => unary!(int, I, U, |a| i32::from(a as u16)),
                O::I2s => unary!(int, I, U, |a| i32::from(a as i16)),
                O::L2i => unary!(long, I, U, |a| a as i32),
                O::L2f => unary!(long, F, U, |a| a as f32),
                O::L2d => unary!(long, D, Uw, |a| a as f64),
                O::F2i => unary!(float, I, U, |a| a as i32),
                O::F2l => unary!(float, J, Uw, |a| a as i64),
                O::F2d => unary!(float, D, Uw, |a| f64::from(a)),
                O::D2i => unary!(double, I, U, |a| a as i32),
                O::D2l => unary!(double, J, Uw, |a| a as i64),
                O::D2f => unary!(double, F, U, |a| a as f32),
                O::Lcmp => binary!(long, I, U, |a, b| a.cmp(&b) as i32),
                O::Fcmpl | O::Fcmpg => {
                    let nan = if matches!(opcode, O::Fcmpg) { 1 } else { -1 };
                    binary!(float, I, U, |a, b| a
                        .partial_cmp(&b)
                        .map_or(nan, |o| o as i32));
                }
                O::Dcmpl | O::Dcmpg => {
                    let nan = if matches!(opcode, O::Dcmpg) { 1 } else { -1 };
                    binary!(double, I, U, |a, b| a
                        .partial_cmp(&b)
                        .map_or(nan, |o| o as i32));
                }
                O::Ifeq(delta)
                | O::Ifne(delta)
                | O::Iflt(delta)
                | O::Ifge(delta)
                | O::Ifgt(delta)
                | O::Ifle(delta) => {
                    let value = int!().ok_or(Stop)?;
                    let taken = match opcode {
                        O::Ifeq(_) => value == 0,
                        O::Ifne(_) => value != 0,
                        O::Iflt(_) => value < 0,
                        O::Ifge(_) => value >= 0,
                        O::Ifgt(_) => value > 0,
                        _ => value <= 0,
                    };
                    if taken {
                        next = jump(*delta)?;
                    }
                }
                O::IfIcmpeq(delta)
                | O::IfIcmpne(delta)
                | O::IfIcmplt(delta)
                | O::IfIcmpge(delta)
                | O::IfIcmpgt(delta)
                | O::IfIcmple(delta) => {
                    let right = int!().ok_or(Stop)?;
                    let left = int!().ok_or(Stop)?;
                    let taken = match opcode {
                        O::IfIcmpeq(_) => left == right,
                        O::IfIcmpne(_) => left != right,
                        O::IfIcmplt(_) => left < right,
                        O::IfIcmpge(_) => left >= right,
                        O::IfIcmpgt(_) => left > right,
                        _ => left <= right,
                    };
                    if taken {
                        next = jump(*delta)?;
                    }
                }
                O::Goto(delta) => next = jump(*delta)?,
                O::Tableswitch(table) => {
                    let key = int!().ok_or(Stop)?;
                    let delta = if (table.low..=table.high).contains(&key) {
                        *table
                            .jumps
                            .get(usize::try_from(key - table.low).map_err(|_| Stop)?)
                            .ok_or(Stop)?
                    } else {
                        table.default
                    };
                    next = jump(delta)?;
                }
                O::Lookupswitch(table) => {
                    let key = int!().ok_or(Stop)?;
                    let delta = table
                        .match_offsets
                        .iter()
                        .find(|(case, _)| *case == key)
                        .map_or(table.default, |(_, delta)| *delta);
                    next = jump(delta)?;
                }
                O::Ireturn | O::Lreturn | O::Freturn | O::Dreturn | O::Areturn => {
                    return Ok(Some(pop!()));
                }
                O::Return => return Ok(None),
                O::Getstatic(member) => {
                    let owner = member.class_name.as_ref();
                    if owner != class {
                        self.initialize(owner);
                    }
                    let wide = matches!(member.name_and_type.descriptor.as_ref(), "J" | "D");
                    let value = self
                        .owner(owner, &member.name_and_type.name)
                        .and_then(|owner| {
                            self.finals
                                .get(&(owner, member.name_and_type.name.to_string()))
                                .copied()
                        })
                        .unwrap_or(unknown(wide));
                    stack.push(value);
                }
                O::Putstatic(member) => {
                    let value = pop!();
                    let name = member.name_and_type.name.as_ref();
                    let field = self
                        .classes
                        .get(member.class_name.as_ref())
                        .and_then(|file| {
                            file.fields.iter().find(|field| {
                                field.name == name
                                    && field.access_flags.contains(
                                        FieldAccessFlags::STATIC | FieldAccessFlags::FINAL,
                                    )
                            })
                        });
                    match field {
                        // Java stores a final static only from its own class's `<clinit>`.
                        Some(field) if member.class_name == class => {
                            if let V::A(array) = value {
                                let private =
                                    field.access_flags.contains(FieldAccessFlags::PRIVATE);
                                self.arrays[array].held = !self.read_only(class, name, private);
                            }
                            let value = narrow(&field.descriptor.field_type, value);
                            self.finals
                                .insert((class.to_owned(), name.to_owned()), value);
                        }
                        _ => self.lose(&[value], false),
                    }
                }
                O::Newarray(element) => {
                    use cafebabe::bytecode::PrimitiveArrayType as P;
                    let length = int!().ok_or(Stop)?;
                    let length = usize::try_from(length).map_err(|_| Stop)?;
                    if length > 1 << 20 {
                        return Err(Stop);
                    }
                    let (zero, element) = match element {
                        P::Boolean => (I(0), Element::Boolean),
                        P::Byte => (I(0), Element::Byte),
                        P::Char => (I(0), Element::Char),
                        P::Short => (I(0), Element::Short),
                        P::Int => (I(0), Element::Other),
                        P::Long => (J(0), Element::Other),
                        P::Float => (F(0.0), Element::Other),
                        P::Double => (D(0.0), Element::Other),
                    };
                    self.arrays.push(Array {
                        element,
                        values: vec![zero; length],
                        lost: false,
                        held: false,
                    });
                    stack.push(V::A(self.arrays.len() - 1));
                }
                O::Arraylength => match pop!() {
                    V::A(array) => {
                        stack.push(I(
                            i32::try_from(self.arrays[array].values.len()).map_err(|_| Stop)?
                        ));
                    }
                    _ => stack.push(U),
                },
                O::Iaload
                | O::Laload
                | O::Faload
                | O::Daload
                | O::Baload
                | O::Caload
                | O::Saload => {
                    let position = int!();
                    let array = pop!();
                    let wide = matches!(opcode, O::Laload | O::Daload);
                    stack.push(match (array, position) {
                        (V::A(array), Some(position)) if !self.arrays[array].lost => *self.arrays
                            [array]
                            .values
                            .get(usize::try_from(position).map_err(|_| Stop)?)
                            .ok_or(Stop)?,
                        _ => unknown(wide),
                    });
                }
                O::Iastore
                | O::Lastore
                | O::Fastore
                | O::Dastore
                | O::Bastore
                | O::Castore
                | O::Sastore => {
                    let value = pop!();
                    let position = int!();
                    let array = pop!();
                    if let V::A(array) = array {
                        let array = &mut self.arrays[array];
                        let value = match (array.element, value) {
                            (Element::Boolean, I(value)) => I(value & 1),
                            (Element::Byte, I(value)) => I(i32::from(value as i8)),
                            (Element::Char, I(value)) => I(i32::from(value as u16)),
                            (Element::Short, I(value)) => I(i32::from(value as i16)),
                            _ => value,
                        };
                        match position {
                            Some(position) => {
                                *array
                                    .values
                                    .get_mut(usize::try_from(position).map_err(|_| Stop)?)
                                    .ok_or(Stop)? = value;
                            }
                            None => array.lost = true,
                        }
                    }
                }
                O::Invokestatic(member)
                | O::Invokevirtual(member)
                | O::Invokespecial(member)
                | O::Invokeinterface(member, _) => {
                    let descriptor = member.name_and_type.descriptor.as_ref();
                    let (parameters, result) = signature(descriptor).ok_or(Stop)?;
                    let mut arguments = Vec::with_capacity(parameters.len());
                    for _ in &parameters {
                        arguments.push(pop!());
                    }
                    arguments.reverse();
                    let known = matches!(opcode, O::Invokestatic(_))
                        && arguments.iter().all(|value| !matches!(value, U | Uw));
                    let owner = member.class_name.as_ref();
                    let called = if known && self.classes.contains_key(owner) {
                        if owner != class {
                            self.initialize(owner);
                        }
                        let name = &member.name_and_type.name;
                        self.call(owner, name, descriptor, arguments.clone(), depth + 1)
                            .ok()
                    } else {
                        None
                    };
                    // A call it cannot follow: its result is unknown.
                    let value = if let Some(value) = called {
                        value
                    } else {
                        if !matches!(opcode, O::Invokestatic(_)) {
                            arguments.push(pop!());
                        }
                        self.lose(&arguments, true);
                        result.map(unknown)
                    };
                    if let Some(value) = value {
                        stack.push(value);
                    }
                }
                O::Invokedynamic(call) => {
                    let (parameters, result) =
                        signature(call.name_and_type.descriptor.as_ref()).ok_or(Stop)?;
                    let mut arguments = Vec::new();
                    for _ in &parameters {
                        arguments.push(pop!());
                    }
                    self.lose(&arguments, false);
                    if let Some(wide) = result {
                        stack.push(unknown(wide));
                    }
                }
                O::New(_) => stack.push(U),
                O::Anewarray(_) => {
                    int!();
                    stack.push(U);
                }
                O::Checkcast(_) => {}
                O::Instanceof(_) => {
                    pop!();
                    stack.push(U);
                }
                O::Getfield(member) => {
                    pop!();
                    stack.push(unknown(matches!(
                        member.name_and_type.descriptor.as_ref(),
                        "J" | "D"
                    )));
                }
                O::Putfield(_) => {
                    let value = pop!();
                    pop!();
                    self.lose(&[value], false);
                }
                O::Aaload => {
                    pop!();
                    pop!();
                    stack.push(U);
                }
                O::Aastore => {
                    let value = pop!();
                    pop!();
                    pop!();
                    self.lose(&[value], false);
                }
                O::Monitorenter | O::Monitorexit => {
                    pop!();
                }
                O::Ifnull(_)
                | O::Ifnonnull(_)
                | O::IfAcmpeq(_)
                | O::IfAcmpne(_)
                | O::Athrow
                | O::Multianewarray(..)
                | O::Dup2X2
                | O::Jsr(_)
                | O::Ret(_)
                | O::Breakpoint
                | O::Impdep1
                | O::Impdep2 => return Err(Stop),
            }
            index = next;
        }
    }

    /// The class that declares the static field `name` as Java resolves it from `class`.
    fn owner(&self, class: &str, name: &str) -> Option<String> {
        let mut current = Some(class);
        while let Some(owner) = current {
            let file = self.classes.get(owner)?;
            if file.fields.iter().any(|field| {
                field.name == name && field.access_flags.contains(FieldAccessFlags::STATIC)
            }) {
                return Some(owner.to_owned());
            }
            current = file.super_class.as_deref();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_method_signatures() {
        assert_eq!(
            super::signature("(I[JLjava/lang/String;D)J"),
            Some((vec![false, false, false, true], Some(true)))
        );
        assert_eq!(super::signature("()V"), Some((vec![], None)));
    }
}
