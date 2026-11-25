//! `equals` and `hashCode` on any object. Two module functions switch on the class id:
//! strings and boxes use their own comparison, a class of the JAR that overrides the method
//! calls its compiled override, and the rest take `Object`'s. `Object.equals` is identity, but
//! `Object.hashCode` is the JVM's identity hash, which nothing can reproduce, so it reports
//! `UNSUPPORTED`, as an override that did not compile does.

use super::boxes::{BOXES, box_equals, box_hash};
use super::exceptions::UNSUPPORTED;
use super::{Emitter, FuncId, Key, Kind, MemberRef, OBJECT_HEADER, Plain, Value};
use crate::Result;
use cranelift_codegen::ir::{AbiParam, InstBuilder, MemFlagsData, UserFuncName, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::Module;
use std::collections::HashMap;

pub(super) const EQUALS: (&str, &str) = ("equals", "(Ljava/lang/Object;)Z");
pub(super) const HASH_CODE: (&str, &str) = ("hashCode", "()I");
pub(super) const TO_STRING: (&str, &str) = ("toString", "()Ljava/lang/String;");

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ObjectCall {
    Equals,
    HashCode,
    ToString,
}

impl ObjectCall {
    /// Arguments after the receiver, and the result.
    pub(super) const fn signature(self) -> (&'static [Kind], Kind) {
        match self {
            Self::Equals => (&[Kind::Ref], Kind::Int),
            Self::HashCode => (&[], Kind::Int),
            Self::ToString => (&[], Kind::Ref),
        }
    }

    const fn method(self) -> (&'static str, &'static str) {
        match self {
            Self::Equals => EQUALS,
            Self::HashCode => HASH_CODE,
            Self::ToString => TO_STRING,
        }
    }
}

/// `equals` or `hashCode` on a reference whose class the frontend knows.
pub(super) fn object_call(member: &MemberRef<'_>, plain: &Plain) -> Option<ObjectCall> {
    let method = (
        member.name_and_type.name.as_ref(),
        member.name_and_type.descriptor.as_ref(),
    );
    let call = if method == EQUALS {
        ObjectCall::Equals
    } else if method == HASH_CODE {
        ObjectCall::HashCode
    } else if method == TO_STRING {
        ObjectCall::ToString
    } else {
        return None;
    };
    plain
        .is_reference(member.class_name.as_ref())
        .then_some(call)
}

/// The JAR's overrides of `method`: what a call through `Object` can reach.
pub(super) fn overrides(plain: &Plain, method: (&str, &str)) -> Vec<Key> {
    plain
        .methods
        .iter()
        .filter(|(_, name, descriptor)| (name.as_str(), descriptor.as_str()) == method)
        .cloned()
        .collect()
}

/// The module functions `equals(this, other, status, arena)` and `hashCode(this, status,
/// arena)` for non-null receivers.
pub(super) struct ObjectHelpers {
    pub(super) equals: FuncId,
    pub(super) hash: FuncId,
    pub(super) to_string: FuncId,
}

impl Emitter<'_> {
    pub(super) fn object_helpers(
        &mut self,
        plain: &Plain,
        ids: &HashMap<Key, (FuncId, Vec<Kind>, Kind)>,
    ) -> Result<ObjectHelpers> {
        let equals = self.object_helper(plain, ids, ObjectCall::Equals)?;
        let hash = self.object_helper(plain, ids, ObjectCall::HashCode)?;
        let to_string = self.string_helper(plain, ids)?;
        Ok(ObjectHelpers {
            equals,
            hash,
            to_string,
        })
    }

    /// `toString(this, status, arena)`: a string is itself, a box its value as the box's
    /// `toString` writes it, a builder its contents and a class of the JAR its compiled
    /// override. `Object.toString` holds the identity hash, and lists, maps and exceptions
    /// write their contents: those report `UNSUPPORTED`.
    fn string_helper(
        &mut self,
        plain: &Plain,
        ids: &HashMap<Key, (FuncId, Vec<Kind>, Kind)>,
    ) -> Result<FuncId> {
        use super::boxes::BoxType;
        use super::strings::Piece;
        let pointer = types::I64;
        let mut context = self.module.make_context();
        context
            .func
            .signature
            .params
            .extend((0..3).map(|_| AbiParam::new(pointer)));
        context.func.signature.returns.push(AbiParam::new(pointer));
        let id = self
            .module
            .declare_anonymous_function(&context.func.signature)?;
        context.func.name = UserFuncName::user(0, id.as_u32());
        let mut targets: Vec<(i64, Option<cranelift_codegen::ir::FuncRef>)> = Vec::new();
        for (class, &class_id) in &plain.ids {
            if let Some(key) = plain.resolve(class, TO_STRING.0, TO_STRING.1) {
                let reference = ids.get(&key).map(|(function, ..)| {
                    self.module
                        .declare_func_in_func(*function, &mut context.func)
                });
                targets.push((class_id, reference));
            }
        }
        let config = self.module.target_config();
        let mut frontend = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut context.func, &mut frontend);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let params = b.block_params(entry).to_vec();
        let (this, status, arena) = (params[0], params[1], params[2]);
        let class = b.ins().load(types::I64, MemFlagsData::new(), this, 0);
        let mut switch = cranelift_frontend::Switch::new();
        let fallback = b.create_block();
        let mut case = |b: &mut FunctionBuilder<'_>, class_id: i64| {
            let block = b.create_block();
            switch.set_entry(class_id as u128, block);
            block
        };
        let string_block = case(&mut b, self.string_id);
        let builder_block = case(&mut b, plain.ids[super::strings::STRING_BUILDER]);
        let box_blocks: Vec<_> = BOXES
            .into_iter()
            .map(|kind| (kind, case(&mut b, self.box_ids[&kind])))
            .collect();
        let cases: Vec<_> = targets
            .iter()
            .map(|&(class_id, target)| (case(&mut b, class_id), target))
            .collect();
        switch.emit(&mut b, class, fallback);
        b.switch_to_block(string_block);
        b.ins().return_(&[this]);
        b.switch_to_block(builder_block);
        let mut stack = vec![this];
        self.builder_call(
            &mut b,
            super::strings::BuilderCall::ToString,
            &mut stack,
            status,
            arena,
            Kind::Long,
        )?;
        b.ins().return_(&[stack[0]]);
        for (kind, block) in box_blocks {
            b.switch_to_block(block);
            let value = b
                .ins()
                .load(kind.kind().ty(), MemFlagsData::new(), this, OBJECT_HEADER);
            let piece = match kind {
                BoxType::Long => Piece::Long,
                BoxType::Character => Piece::Char,
                BoxType::Boolean => Piece::Boolean,
                BoxType::Float => Piece::Float,
                BoxType::Double => Piece::Double,
                BoxType::Byte | BoxType::Short | BoxType::Integer => Piece::Int,
            };
            let mut stack = vec![value];
            self.concat(&mut b, &[piece], &mut stack, status, arena, Kind::Long)?;
            b.ins().return_(&[stack[0]]);
        }
        let unsupported = |b: &mut FunctionBuilder<'_>| {
            let code = b.ins().iconst(types::I32, UNSUPPORTED);
            b.ins().store(MemFlagsData::new(), code, status, 0);
            let zero = b.ins().iconst(types::I64, 0);
            b.ins().return_(&[zero]);
        };
        for (block, target) in cases {
            b.switch_to_block(block);
            match target {
                Some(target) => {
                    let found = b.ins().call(target, &[this, status, arena]);
                    let value = b.inst_results(found)[0];
                    b.ins().return_(&[value]);
                }
                None => unsupported(&mut b),
            }
        }
        b.switch_to_block(fallback);
        unsupported(&mut b);
        b.seal_all_blocks();
        b.finalize(config);
        self.module.define_function(id, &mut context)?;
        Ok(id)
    }

    fn object_helper(
        &mut self,
        plain: &Plain,
        ids: &HashMap<Key, (FuncId, Vec<Kind>, Kind)>,
        call: ObjectCall,
    ) -> Result<FuncId> {
        let pointer = types::I64;
        let mut context = self.module.make_context();
        let signature = &mut context.func.signature;
        let arguments = if call == ObjectCall::Equals { 2 } else { 1 };
        signature
            .params
            .extend((0..arguments + 2).map(|_| AbiParam::new(pointer)));
        signature.returns.push(AbiParam::new(types::I32));
        let id = self
            .module
            .declare_anonymous_function(&context.func.signature)?;
        context.func.name = UserFuncName::user(0, id.as_u32());
        let string_helper = {
            let helpers = self.helpers.as_ref().ok_or("funciones de cadenas")?;
            if call == ObjectCall::Equals {
                helpers.equals
            } else {
                helpers.hash
            }
        };
        let string_helper = self
            .module
            .declare_func_in_func(string_helper, &mut context.func);
        // Each class's own override, when it compiled; `None` when it did not.
        let mut targets: Vec<(i64, Option<cranelift_codegen::ir::FuncRef>)> = Vec::new();
        let (name, descriptor) = call.method();
        for (class, &class_id) in &plain.ids {
            if let Some(key) = plain.resolve(class, name, descriptor) {
                let reference = ids.get(&key).map(|(function, ..)| {
                    self.module
                        .declare_func_in_func(*function, &mut context.func)
                });
                targets.push((class_id, reference));
            }
        }
        let config = self.module.target_config();
        let mut frontend = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut context.func, &mut frontend);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let params = b.block_params(entry).to_vec();
        let this = params[0];
        let other = (call == ObjectCall::Equals).then(|| params[1]);
        let (status, arena) = (params[arguments], params[arguments + 1]);
        let class = b.ins().load(types::I64, MemFlagsData::new(), this, 0);
        let mut switch = cranelift_frontend::Switch::new();
        let fallback = b.create_block();
        let mut cases = Vec::new();
        let mut case = |b: &mut FunctionBuilder<'_>, class_id: i64| {
            let block = b.create_block();
            switch.set_entry(class_id as u128, block);
            block
        };
        let string_block = case(&mut b, self.string_id);
        let box_blocks: Vec<_> = BOXES
            .into_iter()
            .map(|kind| (kind, case(&mut b, self.box_ids[&kind])))
            .collect();
        for &(class_id, target) in &targets {
            cases.push((case(&mut b, class_id), target));
        }
        // Lists, maps, views and entries compare and hash their contents, which this does not do.
        for class in [super::collections::ARRAY_LIST, super::host::FOREIGN]
            .into_iter()
            .chain(super::maps::CLASSES)
        {
            cases.push((case(&mut b, plain.ids[class]), None));
        }
        switch.emit(&mut b, class, fallback);
        b.switch_to_block(string_block);
        let value = if let Some(other) = other {
            let found = b.ins().call(string_helper, &[this, other]);
            b.inst_results(found)[0]
        } else {
            let chars = b
                .ins()
                .load(types::I64, MemFlagsData::new(), this, OBJECT_HEADER);
            let found = b.ins().call(string_helper, &[chars]);
            b.inst_results(found)[0]
        };
        b.ins().return_(&[value]);
        for (kind, block) in box_blocks {
            b.switch_to_block(block);
            let value = match other {
                Some(other) => box_equals(&mut b, kind, this, other, self.box_ids[&kind]),
                None => box_hash(&mut b, kind, this),
            };
            b.ins().return_(&[value]);
        }
        let unsupported = |b: &mut FunctionBuilder<'_>| {
            let code = b.ins().iconst(types::I32, UNSUPPORTED);
            b.ins().store(MemFlagsData::new(), code, status, 0);
            let zero = b.ins().iconst(types::I32, 0);
            b.ins().return_(&[zero]);
        };
        for (block, target) in cases {
            b.switch_to_block(block);
            match target {
                Some(target) => {
                    let mut values = vec![this];
                    values.extend(other);
                    values.extend([status, arena]);
                    let found = b.ins().call(target, &values);
                    let value = b.inst_results(found)[0];
                    b.ins().return_(&[value]);
                }
                None => unsupported(&mut b),
            }
        }
        b.switch_to_block(fallback);
        match other {
            Some(other) => {
                let same =
                    b.ins()
                        .icmp(cranelift_codegen::ir::condcodes::IntCC::Equal, this, other);
                let same = b.ins().uextend(types::I32, same);
                b.ins().return_(&[same]);
            }
            None => unsupported(&mut b),
        }
        b.seal_all_blocks();
        b.finalize(config);
        self.module.define_function(id, &mut context)?;
        Ok(id)
    }

    pub(super) fn object_call(
        &mut self,
        b: &mut FunctionBuilder<'_>,
        call: ObjectCall,
        stack: &mut Vec<Value>,
        status: Value,
        arena: Value,
        result: Kind,
    ) -> Result<()> {
        let mut values = stack.split_off(stack.len() - call.signature().0.len() - 1);
        super::null_check(b, status, result, values[0]);
        let helpers = self.object_helpers.as_ref().ok_or("funciones de objetos")?;
        let helper = match call {
            ObjectCall::Equals => helpers.equals,
            ObjectCall::HashCode => helpers.hash,
            ObjectCall::ToString => helpers.to_string,
        };
        let helper = self.module.declare_func_in_func(helper, b.func);
        values.extend([status, arena]);
        let found = b.ins().call(helper, &values);
        let value = b.inst_results(found)[0];
        super::propagate(b, status, result);
        stack.push(value);
        Ok(())
    }
}
