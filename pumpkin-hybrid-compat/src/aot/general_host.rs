//! Host interfaces: interfaces outside the JDK, such as Bukkit's, that no class of the JAR
//! implements. Their objects belong to the server, which keeps one wrapper `[FOREIGN id,
//! handle]` per object in its own memory, so `==` between them is Java's identity. A call on
//! one goes through the exported table `pumpkin_aot_host`, which the server fills before the
//! first call: slot `i` is `fn(slot, receiver, arguments…, status, arena) -> i64`, with each
//! reference passed as its pointer. Strings the server returns or passes are immutable objects
//! with the module's layout, built in the server's memory with the exported class ids.

use super::{Emitter, Key, Kind, MemberRef, Plain, Value};
use crate::Result;
use cafebabe::{ClassFile, bytecode::Opcode};
use cranelift_codegen::ir::{AbiParam, InstBuilder, MemFlagsData, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::{DataDescription, DataId, Linkage, Module};
use std::collections::{BTreeMap, BTreeSet};

/// The class of the server's wrappers.
pub(super) const FOREIGN: &str = "pumpkin/Foreign";
pub(super) const FOREIGN_BYTES: i32 = 16;
pub(super) const HOST_TABLE: &str = "pumpkin_aot_host";
pub(super) const STRING_ID: &str = "pumpkin_aot_string_id";
pub(super) const FOREIGN_ID: &str = "pumpkin_aot_foreign_id";
/// Arguments a host method may take, besides its receiver.
const MAX_ARGUMENTS: usize = 4;

/// What crosses to the server: integers of up to 64 bits, strings and server objects.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Wire {
    Int,
    Long,
    Str,
    Foreign,
    Void,
}

impl Wire {
    pub(super) const fn kind(self) -> Kind {
        match self {
            Self::Int => Kind::Int,
            Self::Long => Kind::Long,
            Self::Str | Self::Foreign => Kind::Ref,
            Self::Void => Kind::Void,
        }
    }
}

/// The wire types of a method descriptor, when every type can cross.
pub(super) fn wires(descriptor: &str, foreign: &BTreeSet<String>) -> Option<(Vec<Wire>, Wire)> {
    let (parameters, result) = descriptor.strip_prefix('(')?.split_once(')')?;
    let one = |rest: &mut &str| -> Option<Wire> {
        let wire = match rest.as_bytes().first()? {
            b'Z' | b'B' | b'C' | b'S' | b'I' => Wire::Int,
            b'J' => Wire::Long,
            b'V' => Wire::Void,
            b'L' => {
                let (name, after) = rest[1..].split_once(';')?;
                *rest = after;
                return if name == super::strings::STRING {
                    Some(Wire::Str)
                } else if foreign.contains(name) {
                    Some(Wire::Foreign)
                } else {
                    None
                };
            }
            _ => return None,
        };
        *rest = &rest[1..];
        Some(wire)
    };
    let mut rest = parameters;
    let mut list = Vec::new();
    while !rest.is_empty() {
        let wire = one(&mut rest)?;
        if wire == Wire::Void {
            return None;
        }
        list.push(wire);
    }
    let mut rest = result;
    let returned = one(&mut rest)?;
    rest.is_empty().then_some((list, returned))
}

/// Entry points take primitives, strings and server objects, all of which the server owns.
pub(super) fn exportable(descriptor: &str, foreign: &BTreeSet<String>) -> bool {
    let Some(parameters) = descriptor
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(')'))
        .map(|(parameters, _)| parameters)
    else {
        return false;
    };
    let mut rest = parameters;
    while let Some(first) = rest.chars().next() {
        if "ZBCSIJFD".contains(first) {
            rest = &rest[1..];
            continue;
        }
        let Some((name, after)) = rest.strip_prefix('L').and_then(|name| name.split_once(';'))
        else {
            return false;
        };
        if name != super::strings::STRING && !foreign.contains(name) {
            return false;
        }
        rest = after;
    }
    true
}

/// The interfaces called through `invokeinterface` that are outside the JDK and implemented by
/// no class the frontend knows, and a table slot for each of their methods.
pub(super) fn host_interfaces(
    parsed: &[ClassFile<'_>],
    plain: &Plain,
) -> (BTreeSet<String>, BTreeMap<Key, usize>) {
    let mut members: Vec<MemberRef<'_>> = Vec::new();
    for class in parsed {
        for method in &class.methods {
            let Ok(body) = super::unique_code_body(method) else {
                continue;
            };
            let Some(code) = body.bytecode.as_ref() else {
                continue;
            };
            for (_, opcode) in &code.opcodes {
                if let Opcode::Invokeinterface(member, _) = opcode {
                    members.push(member.clone());
                }
            }
        }
    }
    // Each owner once: `family` walks every class.
    let owners: BTreeSet<String> = members
        .iter()
        .map(|member| member.class_name.to_string())
        .collect();
    let foreign: BTreeSet<String> = owners
        .into_iter()
        .filter(|owner| {
            !owner.starts_with("java/")
                && !owner.starts_with("javax/")
                && plain.family(owner).is_empty()
        })
        .collect();
    let mut slots = BTreeMap::new();
    for member in &members {
        let key = super::member_key(member);
        if slots.contains_key(&key) || !foreign.contains(&key.0) {
            continue;
        }
        if wires(&key.2, &foreign).is_some_and(|(arguments, _)| arguments.len() <= MAX_ARGUMENTS) {
            let slot = slots.len();
            slots.insert(key, slot);
        }
    }
    (foreign, slots)
}

/// Exported data the server reads: the class ids it writes into its wrappers and strings,
/// and the table of its functions.
pub(super) struct HostData {
    pub(super) table: DataId,
}

impl Emitter<'_> {
    pub(super) fn host_data(
        &mut self,
        slots: usize,
        string_id: i64,
        foreign_id: i64,
    ) -> Result<HostData> {
        for (name, value) in [(STRING_ID, string_id), (FOREIGN_ID, foreign_id)] {
            let data = self
                .module
                .declare_data(name, Linkage::Export, false, false)?;
            let mut description = DataDescription::new();
            description.define(value.to_le_bytes().to_vec().into_boxed_slice());
            self.module.define_data(data, &description)?;
        }
        let table = self
            .module
            .declare_data(HOST_TABLE, Linkage::Export, true, false)?;
        let mut description = DataDescription::new();
        description.define_zeroinit(8 * slots.max(1));
        self.module.define_data(table, &description)?;
        Ok(HostData { table })
    }

    /// A call to the server: the receiver and the arguments as raw words, then the status
    /// check, since the server may throw.
    #[expect(clippy::too_many_arguments)]
    pub(super) fn host_call(
        &mut self,
        b: &mut FunctionBuilder<'_>,
        slot: usize,
        arguments: &[Wire],
        returned: Wire,
        stack: &mut Vec<Value>,
        status: Value,
        arena: Value,
        result: Kind,
    ) -> Result<()> {
        let values = stack.split_off(stack.len() - arguments.len());
        let receiver = stack.pop().ok_or("pila vacía")?;
        super::null_check(b, status, result, receiver);
        let table = self.host.as_ref().ok_or("tabla del servidor")?.table;
        let table = self.module.declare_data_in_func(table, b.func);
        let table = b.ins().symbol_value(types::I64, table);
        let function = b.ins().load(
            types::I64,
            MemFlagsData::new(),
            table,
            i32::try_from(slot * 8).map_err(|_| "ranura")?,
        );
        let mut signature = self.module.make_signature();
        signature
            .params
            .extend((0..arguments.len() + 4).map(|_| AbiParam::new(types::I64)));
        signature.returns.push(AbiParam::new(types::I64));
        let signature = b.import_signature(signature);
        let slot = b.ins().iconst(types::I64, slot as i64);
        let mut words = vec![slot, receiver];
        for (&wire, &value) in arguments.iter().zip(&values) {
            words.push(if wire == Wire::Int {
                b.ins().sextend(types::I64, value)
            } else {
                value
            });
        }
        words.extend([status, arena]);
        let call = b.ins().call_indirect(signature, function, &words);
        let word = b.inst_results(call)[0];
        super::propagate(b, status, result);
        match returned {
            Wire::Void => {}
            Wire::Int => stack.push(b.ins().ireduce(types::I32, word)),
            Wire::Long | Wire::Str | Wire::Foreign => stack.push(word),
        }
        Ok(())
    }
}
