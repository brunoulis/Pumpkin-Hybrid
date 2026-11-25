//! Records: the `toString`, `hashCode` and `equals` that javac leaves to
//! `ObjectMethods.bootstrap`, lowered over the record's fields with the JDK's formulas.
//! `toString` is `Name[a=1, b=x]` through the string concatenation, `hashCode` folds
//! `31 * h + hash(component)` from 0, and `equals` asks for the same record class, then compares
//! each component in order: decimals as `Float.compare` and `Double.compare` do, references with
//! `Objects.equals`.

use super::objects::ObjectsCall;
use super::strings::Piece;
use super::{Emitter, Kind, Plain, Value};
use crate::Result;
use cafebabe::ClassFile;
use cafebabe::bytecode::Opcode;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{InstBuilder, MemFlagsData, types};
use cranelift_frontend::FunctionBuilder;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Method {
    ToString,
    HashCode,
    Equals,
}

pub(super) struct Site {
    method: Method,
    record: String,
    simple: String,
    /// Name and descriptor of each component, in declaration order.
    components: Vec<(String, String)>,
}

impl Site {
    /// The values the call takes and the result it pushes.
    pub(super) const fn signature(&self) -> (&'static [Kind], Kind) {
        match self.method {
            Method::ToString => (&[Kind::Ref], Kind::Ref),
            Method::HashCode => (&[Kind::Ref], Kind::Int),
            Method::Equals => (&[Kind::Ref, Kind::Ref], Kind::Int),
        }
    }

    /// Whether the record is a plain class with every component as a field.
    pub(super) fn supported(&self, plain: &Plain) -> bool {
        plain.classes.get(&self.record).is_some_and(|layout| {
            self.components
                .iter()
                .all(|(name, _)| layout.fields.contains_key(name))
        })
    }

    /// The object methods a reference component reaches.
    pub(super) const fn reaches(&self) -> (&'static str, &'static str) {
        match self.method {
            Method::ToString => super::objects::TO_STRING,
            Method::HashCode => super::objects::HASH_CODE,
            Method::Equals => super::objects::EQUALS,
        }
    }
}

/// The `ObjectMethods.bootstrap` call sites, keyed as the lambda and concatenation sites.
pub(super) fn record_sites(parsed: &[ClassFile<'_>]) -> HashMap<(String, u16, String), Site> {
    use cafebabe::attributes::AttributeData;
    use cafebabe::constant_pool::BootstrapArgument;
    let mut sites = HashMap::new();
    for class in parsed {
        let Some(entries) = class
            .attributes
            .iter()
            .find_map(|attribute| match &attribute.data {
                AttributeData::BootstrapMethods(entries) => Some(entries),
                _ => None,
            })
        else {
            continue;
        };
        let simple = class
            .attributes
            .iter()
            .find_map(|attribute| match &attribute.data {
                AttributeData::InnerClasses(inner) => inner
                    .iter()
                    .find(|entry| *entry.inner_class_info == *class.this_class)
                    .map(|entry| entry.inner_name.as_deref().unwrap_or("").to_owned()),
                _ => None,
            })
            .unwrap_or_else(|| {
                class
                    .this_class
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            });
        for method in &class.methods {
            let Ok(body) = super::unique_code_body(method) else {
                continue;
            };
            let Some(code) = body.bytecode.as_ref() else {
                continue;
            };
            for (_, opcode) in &code.opcodes {
                let Opcode::Invokedynamic(call) = opcode else {
                    continue;
                };
                let Some(entry) = entries.get(usize::from(call.attr_index)) else {
                    continue;
                };
                if entry.method.class_name != "java/lang/runtime/ObjectMethods"
                    || entry.method.member_ref.name != "bootstrap"
                {
                    continue;
                }
                let kind = match call.name_and_type.name.as_ref() {
                    "toString" => Method::ToString,
                    "hashCode" => Method::HashCode,
                    "equals" => Method::Equals,
                    _ => continue,
                };
                let [BootstrapArgument::ClassInfo(record), _names, getters @ ..] =
                    entry.arguments.as_slice()
                else {
                    continue;
                };
                let Some(components) = getters
                    .iter()
                    .map(|getter| match getter {
                        BootstrapArgument::MethodHandle(handle) => Some((
                            handle.member_ref.name.to_string(),
                            handle.member_ref.descriptor.to_string(),
                        )),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                sites.insert(
                    (
                        class.this_class.to_string(),
                        call.attr_index,
                        call.name_and_type.descriptor.to_string(),
                    ),
                    Site {
                        method: kind,
                        record: record.to_string(),
                        simple: simple.clone(),
                        components,
                    },
                );
            }
        }
    }
    sites
}

/// The piece `toString` prints a component with.
fn piece(descriptor: &str) -> Piece {
    match descriptor {
        "Z" => Piece::Boolean,
        "C" => Piece::Char,
        "B" | "S" | "I" => Piece::Int,
        "J" => Piece::Long,
        "F" => Piece::Float,
        "D" => Piece::Double,
        "Ljava/lang/String;" => Piece::Str,
        _ => Piece::Object,
    }
}

fn text(text: &str) -> Piece {
    Piece::Text(text.encode_utf16().collect())
}

/// `Float.floatToIntBits` and `Double.doubleToLongBits`: one NaN, so `compare` and `hashCode`
/// see every NaN alike.
fn canonical_bits(b: &mut FunctionBuilder<'_>, value: Value, kind: Kind) -> Value {
    let (ty, nan) = if kind == Kind::Float {
        (types::I32, 0x7fc0_0000_i64)
    } else {
        (types::I64, 0x7ff8_0000_0000_0000_i64)
    };
    let bits = b.ins().bitcast(ty, MemFlagsData::new(), value);
    let canonical = b.ins().iconst(ty, nan);
    let is_nan = b.ins().fcmp(FloatCC::Unordered, value, value);
    b.ins().select(is_nan, canonical, bits)
}

impl Emitter<'_> {
    #[expect(clippy::too_many_arguments)]
    pub(super) fn record_call(
        &mut self,
        b: &mut FunctionBuilder<'_>,
        site: &Site,
        plain: &Plain,
        stack: &mut Vec<Value>,
        status: Value,
        arena: Value,
        result: Kind,
    ) -> Result<()> {
        let layout = &plain.classes[&site.record];
        let load = |b: &mut FunctionBuilder<'_>, object: Value, name: &str| {
            let (kind, _, offset) = layout.fields[name];
            (
                b.ins().load(kind.ty(), MemFlagsData::new(), object, offset),
                kind,
            )
        };
        match site.method {
            Method::ToString => {
                let this = stack.pop().ok_or("pila vacía")?;
                super::null_check(b, status, result, this);
                let mut pieces = vec![text(&format!("{}[", site.simple))];
                for (index, (name, descriptor)) in site.components.iter().enumerate() {
                    let separator = if index == 0 { "" } else { ", " };
                    pieces.push(text(&format!("{separator}{name}=")));
                    pieces.push(piece(descriptor));
                    let (value, _) = load(b, this, name);
                    stack.push(value);
                }
                pieces.push(text("]"));
                self.concat(b, &pieces, stack, status, arena, result)?;
            }
            Method::HashCode => {
                let this = stack.pop().ok_or("pila vacía")?;
                super::null_check(b, status, result, this);
                let mut total = b.ins().iconst(types::I32, 0);
                for (name, descriptor) in &site.components {
                    let (value, kind) = load(b, this, name);
                    let hash = match (descriptor.as_str(), kind) {
                        ("Z", _) => {
                            let yes = b.ins().iconst(types::I32, 1231);
                            let no = b.ins().iconst(types::I32, 1237);
                            b.ins().select(value, yes, no)
                        }
                        (_, Kind::Int) => value,
                        (_, Kind::Long) => {
                            let high = b.ins().ushr_imm_u(value, 32);
                            let folded = b.ins().bxor(value, high);
                            b.ins().ireduce(types::I32, folded)
                        }
                        (_, Kind::Float) => canonical_bits(b, value, Kind::Float),
                        (_, Kind::Double) => {
                            let bits = canonical_bits(b, value, Kind::Double);
                            let high = b.ins().ushr_imm_u(bits, 32);
                            let folded = b.ins().bxor(bits, high);
                            b.ins().ireduce(types::I32, folded)
                        }
                        _ => {
                            stack.push(value);
                            self.objects_call(
                                b,
                                ObjectsCall::HashCode,
                                stack,
                                status,
                                arena,
                                result,
                            )?;
                            stack.pop().ok_or("pila vacía")?
                        }
                    };
                    let scaled = b.ins().imul_imm_s(total, 31);
                    total = b.ins().iadd(scaled, hash);
                }
                stack.push(total);
            }
            Method::Equals => {
                let other = stack.pop().ok_or("pila vacía")?;
                let this = stack.pop().ok_or("pila vacía")?;
                super::null_check(b, status, result, this);
                let done = b.create_block();
                b.append_block_param(done, types::I32);
                let no = b.ins().iconst(types::I32, 0);
                // Records are final: an instance has the record's own class id.
                let present = b.create_block();
                b.ins().brif(other, present, &[], done, &[no.into()]);
                b.switch_to_block(present);
                let class = b.ins().load(types::I64, MemFlagsData::new(), other, 0);
                let same = b
                    .ins()
                    .icmp_imm_s(IntCC::Equal, class, plain.ids[&site.record]);
                let compare = b.create_block();
                let no = b.ins().iconst(types::I32, 0);
                b.ins().brif(same, compare, &[], done, &[no.into()]);
                b.switch_to_block(compare);
                // Each component, in order, decides whether the next one is compared.
                for (name, _) in &site.components {
                    let (mine, kind) = load(b, this, name);
                    let (theirs, _) = load(b, other, name);
                    let equal = match kind {
                        Kind::Float | Kind::Double => {
                            let mine = canonical_bits(b, mine, kind);
                            let theirs = canonical_bits(b, theirs, kind);
                            b.ins().icmp(IntCC::Equal, mine, theirs)
                        }
                        Kind::Ref => {
                            stack.extend([mine, theirs]);
                            self.objects_call(
                                b,
                                ObjectsCall::Equals,
                                stack,
                                status,
                                arena,
                                result,
                            )?;
                            let found = stack.pop().ok_or("pila vacía")?;
                            b.ins().icmp_imm_s(IntCC::NotEqual, found, 0)
                        }
                        _ => b.ins().icmp(IntCC::Equal, mine, theirs),
                    };
                    let next = b.create_block();
                    let no = b.ins().iconst(types::I32, 0);
                    b.ins().brif(equal, next, &[], done, &[no.into()]);
                    b.switch_to_block(next);
                }
                let yes = b.ins().iconst(types::I32, 1);
                b.ins().jump(done, &[yes.into()]);
                b.switch_to_block(done);
                stack.push(b.block_params(done)[0]);
            }
        }
        Ok(())
    }
}
