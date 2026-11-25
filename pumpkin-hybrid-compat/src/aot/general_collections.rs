//! `java.util.ArrayList` and its iterator in the general frontend, through the class and
//! through `List`, `Collection`, `Iterable` and `Iterator`. A list is `[id, Object[], size,
//! modCount]`; its iterator checks `modCount` as the JDK's does. The interfaces bind to these
//! classes only while no other class of the JAR implements them.

use super::{ARRAY_HEADER, Element, Emitter, Kind, MemberRef, Plain, Value};
use crate::Result;
use cranelift_codegen::ir::{InstBuilder, MemFlagsData, condcodes::IntCC, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::{FuncId, Module};

pub(super) const ARRAY_LIST: &str = "java/util/ArrayList";
pub(super) const ITERATOR: &str = "java/util/ArrayList$Itr";
pub(super) const INTERFACES: [&str; 4] = [
    "java/util/List",
    "java/util/Collection",
    "java/lang/Iterable",
    "java/util/Iterator",
];
pub(super) const LIST_BYTES: i32 = 32;
pub(super) const ELEMENTS: i32 = 8;
pub(super) const SIZE: i32 = 16;
pub(super) const MODS: i32 = 24;
pub(super) const ITERATOR_BYTES: i32 = 64;
pub(super) const LIST: i32 = 8;
const CURSOR: i32 = 16;
pub(super) const EXPECTED: i32 = 24;
/// A map iterator's map and the `modCount` it expects, or 0 for a list's iterator.
pub(super) const MAP: i32 = 32;
pub(super) const MAP_EXPECTED: i32 = 40;
/// The index of the element `next` returned, plus one: 0 before `next` and after `remove`.
const LAST: i32 = 48;
/// What a map's iterator returns from its snapshot of nodes: keys, values or the nodes.
pub(super) const KIND: i32 = 56;
/// `IllegalStateException`.
const ILLEGAL_STATE: i64 = 16;
/// The JDK's first capacity of a list built without one.
const DEFAULT_CAPACITY: i64 = 10;
const ILLEGAL_ARGUMENT: i64 = 9;
const INDEX_OUT_OF_BOUNDS: i64 = 12;
const NO_SUCH_ELEMENT: i64 = 13;
pub(super) const CONCURRENT_MODIFICATION: i64 = 14;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CollectionCall {
    Init,
    InitCapacity,
    Add,
    Get,
    Set,
    Size,
    IsEmpty,
    Clear,
    Remove,
    Iterator,
    HasNext,
    Next,
    Contains,
    IndexOf,
    RemoveObject,
    IteratorRemove,
}

impl CollectionCall {
    /// Arguments after the receiver, and the result.
    pub(super) const fn signature(self) -> (&'static [Kind], Kind) {
        match self {
            Self::Init | Self::Clear | Self::IteratorRemove => (&[], Kind::Void),
            Self::InitCapacity => (&[Kind::Int], Kind::Void),
            Self::Add => (&[Kind::Ref], Kind::Int),
            Self::Get | Self::Remove => (&[Kind::Int], Kind::Ref),
            Self::Set => (&[Kind::Int, Kind::Ref], Kind::Ref),
            Self::Size | Self::IsEmpty | Self::HasNext => (&[], Kind::Int),
            Self::Iterator | Self::Next => (&[], Kind::Ref),
            Self::Contains | Self::IndexOf | Self::RemoveObject => (&[Kind::Ref], Kind::Int),
        }
    }
}

/// How the call names its method.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Via {
    Special,
    Virtual,
    Interface,
}

pub(super) fn collection_call(
    member: &MemberRef<'_>,
    via: Via,
    plain: &Plain,
) -> Option<CollectionCall> {
    use CollectionCall as C;
    let class = member.class_name.as_ref();
    let method = (
        member.name_and_type.name.as_ref(),
        member.name_and_type.descriptor.as_ref(),
    );
    // Another implementation of the interfaces would need dispatch between them.
    let foreign = plain.implements.iter().any(|(implementor, all)| {
        !matches!(implementor.as_str(), ARRAY_LIST | ITERATOR)
            && !super::maps::CLASSES.contains(&implementor.as_str())
            && INTERFACES
                .iter()
                .chain(&super::maps::INTERFACES)
                .any(|interface| all.contains(*interface))
    });
    if foreign {
        return None;
    }
    let call = match (via, class, method) {
        (Via::Special, ARRAY_LIST, ("<init>", "()V")) => C::Init,
        (Via::Special, ARRAY_LIST, ("<init>", "(I)V")) => C::InitCapacity,
        (Via::Interface, "java/util/Iterator", ("hasNext", "()Z")) => C::HasNext,
        (Via::Interface, "java/util/Iterator", ("next", "()Ljava/lang/Object;")) => C::Next,
        (Via::Interface, "java/util/Iterator", ("remove", "()V")) => C::IteratorRemove,
        (
            Via::Interface,
            "java/lang/Iterable" | "java/util/Collection" | "java/util/List",
            ("iterator", "()Ljava/util/Iterator;"),
        )
        | (Via::Virtual, ARRAY_LIST, ("iterator", "()Ljava/util/Iterator;")) => C::Iterator,
        (Via::Virtual, ARRAY_LIST, method)
        | (Via::Interface, "java/util/List" | "java/util/Collection", method) => match method {
            ("add", "(Ljava/lang/Object;)Z") => C::Add,
            ("size", "()I") => C::Size,
            ("isEmpty", "()Z") => C::IsEmpty,
            ("clear", "()V") => C::Clear,
            ("contains", "(Ljava/lang/Object;)Z") => C::Contains,
            ("remove", "(Ljava/lang/Object;)Z") => C::RemoveObject,
            ("indexOf", "(Ljava/lang/Object;)I") if class != "java/util/Collection" => C::IndexOf,
            ("get", "(I)Ljava/lang/Object;") if class != "java/util/Collection" => C::Get,
            ("set", "(ILjava/lang/Object;)Ljava/lang/Object;")
                if class != "java/util/Collection" =>
            {
                C::Set
            }
            ("remove", "(I)Ljava/lang/Object;") if class != "java/util/Collection" => C::Remove,
            _ => return None,
        },
        _ => return None,
    };
    Some(call)
}

/// Module functions of the lists.
pub(super) struct CollectionHelpers {
    reserve: FuncId,
    remove: FuncId,
}

/// `indexOf(list, o, status, arena)`, which calls `equals` on `o` as `ArrayList` does.
pub(super) struct Search(pub(super) FuncId);

pub(super) fn slot(b: &mut FunctionBuilder<'_>, elements: Value, index: Value) -> Value {
    let offset = b.ins().imul_imm_s(index, 8);
    let at = b.ins().iadd(elements, offset);
    b.ins().iadd_imm_s(at, i64::from(ARRAY_HEADER))
}

impl Emitter<'_> {
    pub(super) fn collection_helpers(&mut self) -> Result<CollectionHelpers> {
        let flags = MemFlagsData::new;
        let p = types::I64;
        // Capacity for `needed` elements: `max(needed, 1.5 × capacity, 10)`, copying the old.
        let reserve = self.helper(
            &[p, types::I64, p, p],
            types::I64,
            |b, params, _| {
                let (list, needed, status, arena) = (params[0], params[1], params[2], params[3]);
                let elements = b.ins().load(types::I64, flags(), list, ELEMENTS);
                let size = b.ins().load(types::I64, flags(), list, SIZE);
                let present = b.create_block();
                let measured = b.create_block();
                let capacity = b.append_block_param(measured, types::I64);
                let zero = b.ins().iconst(types::I64, 0);
                b.ins()
                    .brif(elements, present, &[], measured, &[zero.into()]);
                b.switch_to_block(present);
                let length = b.ins().load(types::I32, flags(), elements, 0);
                let length = b.ins().uextend(types::I64, length);
                b.ins().jump(measured, &[length.into()]);
                b.switch_to_block(measured);
                let grow = b.create_block();
                let done = b.create_block();
                let full = b.ins().icmp(IntCC::SignedGreaterThan, needed, capacity);
                b.ins().brif(full, grow, &[], done, &[]);
                b.switch_to_block(grow);
                let half = b.ins().sshr_imm_s(capacity, 1);
                let larger = b.ins().iadd(capacity, half);
                let larger = b.ins().smax(larger, needed);
                let minimum = b.ins().iconst(types::I64, DEFAULT_CAPACITY);
                let larger = b.ins().smax(larger, minimum);
                let bytes = b.ins().imul_imm_s(larger, 8);
                let bytes = b.ins().iadd_imm_s(bytes, i64::from(ARRAY_HEADER));
                let grown = super::allocate(b, arena, status, Kind::Long, bytes);
                let length = b.ins().ireduce(types::I32, larger);
                b.ins().store(flags(), length, grown, 0);
                let tag = b.ins().iconst(types::I32, Element::Ref as i64 + 1);
                b.ins().store(flags(), tag, grown, 4);
                let head = b.create_block();
                let i = b.append_block_param(head, types::I64);
                let body = b.create_block();
                let copied = b.create_block();
                b.ins().jump(head, &[zero.into()]);
                b.switch_to_block(head);
                let more = b.ins().icmp(IntCC::SignedLessThan, i, size);
                b.ins().brif(more, body, &[], copied, &[]);
                b.switch_to_block(body);
                let from = slot(b, elements, i);
                let value = b.ins().load(types::I64, flags(), from, 0);
                let to = slot(b, grown, i);
                b.ins().store(flags(), value, to, 0);
                let next = b.ins().iadd_imm_s(i, 1);
                b.ins().jump(head, &[next.into()]);
                b.switch_to_block(copied);
                b.ins().store(flags(), grown, list, ELEMENTS);
                b.ins().jump(done, &[]);
                b.switch_to_block(done);
                let zero = b.ins().iconst(types::I64, 0);
                b.ins().return_(&[zero]);
            },
            None,
        )?;
        // `remove(index)` on a checked index: shifts the tail left and returns the element.
        let remove = self.helper(
            &[p, types::I64],
            p,
            |b, params, _| {
                let (list, index) = (params[0], params[1]);
                let elements = b.ins().load(types::I64, flags(), list, ELEMENTS);
                let size = b.ins().load(types::I64, flags(), list, SIZE);
                let at = slot(b, elements, index);
                let removed = b.ins().load(types::I64, flags(), at, 0);
                let last = b.ins().iadd_imm_s(size, -1);
                let head = b.create_block();
                let i = b.append_block_param(head, types::I64);
                let body = b.create_block();
                let shifted = b.create_block();
                b.ins().jump(head, &[index.into()]);
                b.switch_to_block(head);
                let more = b.ins().icmp(IntCC::SignedLessThan, i, last);
                b.ins().brif(more, body, &[], shifted, &[]);
                b.switch_to_block(body);
                let next = b.ins().iadd_imm_s(i, 1);
                let from = slot(b, elements, next);
                let value = b.ins().load(types::I64, flags(), from, 0);
                let to = slot(b, elements, i);
                b.ins().store(flags(), value, to, 0);
                b.ins().jump(head, &[next.into()]);
                b.switch_to_block(shifted);
                let end = slot(b, elements, last);
                let null = b.ins().iconst(types::I64, 0);
                b.ins().store(flags(), null, end, 0);
                b.ins().store(flags(), last, list, SIZE);
                let mods = b.ins().load(types::I64, flags(), list, MODS);
                let mods = b.ins().iadd_imm_s(mods, 1);
                b.ins().store(flags(), mods, list, MODS);
                b.ins().return_(&[removed]);
            },
            None,
        )?;
        Ok(CollectionHelpers { reserve, remove })
    }

    /// The first index whose element equals `o` (`==` for null), or -1.
    pub(super) fn search_helper(&mut self, equals: FuncId) -> Result<Search> {
        let flags = MemFlagsData::new;
        let p = types::I64;
        let id = self.helper(
            &[p, p, p, p],
            types::I64,
            |b, params, equals| {
                let (list, wanted, status, arena) = (params[0], params[1], params[2], params[3]);
                let elements = b.ins().load(types::I64, flags(), list, ELEMENTS);
                let size = b.ins().load(types::I64, flags(), list, SIZE);
                let head = b.create_block();
                let i = b.append_block_param(head, types::I64);
                let body = b.create_block();
                let null = b.create_block();
                let compare = b.create_block();
                let matched = b.create_block();
                let next = b.create_block();
                let missing = b.create_block();
                let zero = b.ins().iconst(types::I64, 0);
                b.ins().jump(head, &[zero.into()]);
                b.switch_to_block(head);
                let more = b.ins().icmp(IntCC::SignedLessThan, i, size);
                b.ins().brif(more, body, &[], missing, &[]);
                b.switch_to_block(body);
                let at = slot(b, elements, i);
                let element = b.ins().load(types::I64, flags(), at, 0);
                b.ins().brif(wanted, compare, &[], null, &[]);
                b.switch_to_block(null);
                b.ins().brif(element, next, &[], matched, &[]);
                b.switch_to_block(compare);
                let found = b
                    .ins()
                    .call(equals.expect("equals"), &[wanted, element, status, arena]);
                let equal = b.inst_results(found)[0];
                let thrown = b.ins().load(types::I32, flags(), status, 0);
                let fine = b.create_block();
                b.ins().brif(thrown, missing, &[], fine, &[]);
                b.switch_to_block(fine);
                b.ins().brif(equal, matched, &[], next, &[]);
                b.switch_to_block(next);
                let following = b.ins().iadd_imm_s(i, 1);
                b.ins().jump(head, &[following.into()]);
                b.switch_to_block(matched);
                b.ins().return_(&[i]);
                b.switch_to_block(missing);
                let none = b.ins().iconst(types::I64, -1);
                b.ins().return_(&[none]);
            },
            Some(equals),
        )?;
        Ok(Search(id))
    }

    fn collections(&self) -> &CollectionHelpers {
        self.collection_helpers
            .as_ref()
            .expect("funciones de colecciones")
    }

    /// `Objects.checkIndex(index, size)`.
    fn check_index(
        b: &mut FunctionBuilder<'_>,
        list: Value,
        index: Value,
        status: Value,
        result: Kind,
    ) -> Value {
        let size = b.ins().load(types::I64, MemFlagsData::new(), list, SIZE);
        let index = b.ins().sextend(types::I64, index);
        let outside = b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, index, size);
        fail_if(b, outside, status, result, INDEX_OUT_OF_BOUNDS);
        index
    }

    /// `shared` calls name `Collection` or `Iterable`, which a map's views implement too: the
    /// receiver's class picks the list or the view at run time.
    #[expect(clippy::too_many_arguments)]
    pub(super) fn collection_call(
        &mut self,
        b: &mut FunctionBuilder<'_>,
        call: CollectionCall,
        shared: bool,
        stack: &mut Vec<Value>,
        status: Value,
        arena: Value,
        result: Kind,
    ) -> Result<()> {
        use CollectionCall as C;
        let arguments = stack.split_off(stack.len() - call.signature().0.len());
        let this = stack.pop().ok_or("pila vacía")?;
        super::null_check(b, status, result, this);
        let value = if shared
            && matches!(
                call,
                C::Iterator
                    | C::Size
                    | C::IsEmpty
                    | C::Contains
                    | C::Add
                    | C::RemoveObject
                    | C::Clear
            ) {
            // Views and sets share the map functions; the rest is a list.
            let class = b.ins().load(types::I64, MemFlagsData::new(), this, 0);
            let mut is_map = b.ins().iconst(types::I8, 0);
            for id in [
                self.map_ids.set_view,
                self.map_ids.values_view,
                self.map_ids.hash_set,
                self.map_ids.linked_set,
            ] {
                let same = b.ins().icmp_imm_s(IntCC::Equal, class, id);
                is_map = b.ins().bor(is_map, same);
            }
            let view = b.create_block();
            let list = b.create_block();
            let joined = b.create_block();
            let value = (call != C::Clear).then(|| {
                let ty = if call == C::Iterator {
                    types::I64
                } else {
                    types::I32
                };
                b.append_block_param(joined, ty)
            });
            b.ins().brif(is_map, view, &[], list, &[]);
            b.switch_to_block(view);
            let found = match call {
                C::Iterator => Some(self.view_iterator(b, this, status, arena, result)?),
                C::Size => Some(self.view_size(b, this, false)),
                C::IsEmpty => Some(self.view_size(b, this, true)),
                C::Contains => {
                    Some(self.view_contains(b, this, arguments[0], status, arena, result)?)
                }
                C::Add => Some(self.set_add(b, this, arguments[0], status, arena, result)?),
                C::RemoveObject => {
                    Some(self.set_remove(b, this, arguments[0], status, arena, result)?)
                }
                _ => {
                    self.view_clear(b, this, status, result)?;
                    None
                }
            };
            let args: Vec<_> = found.into_iter().map(Into::into).collect();
            b.ins().jump(joined, &args);
            b.switch_to_block(list);
            let found = self.list_call(b, call, this, &arguments, status, arena, result)?;
            let args: Vec<_> = found.into_iter().map(Into::into).collect();
            b.ins().jump(joined, &args);
            b.switch_to_block(joined);
            value
        } else {
            self.list_call(b, call, this, &arguments, status, arena, result)?
        };
        stack.extend(value);
        Ok(())
    }

    #[expect(clippy::too_many_lines, clippy::too_many_arguments)]
    fn list_call(
        &mut self,
        b: &mut FunctionBuilder<'_>,
        call: CollectionCall,
        this: Value,
        arguments: &[Value],
        status: Value,
        arena: Value,
        result: Kind,
    ) -> Result<Option<Value>> {
        use CollectionCall as C;
        let flags = MemFlagsData::new;
        let value = match call {
            C::Init => None,
            C::InitCapacity => {
                let capacity = arguments[0];
                let negative = b.ins().icmp_imm_s(IntCC::SignedLessThan, capacity, 0);
                fail_if(b, negative, status, result, ILLEGAL_ARGUMENT);
                let capacity = b.ins().sextend(types::I64, capacity);
                let bytes = b.ins().imul_imm_s(capacity, 8);
                let bytes = b.ins().iadd_imm_s(bytes, i64::from(ARRAY_HEADER));
                let elements = super::allocate(b, arena, status, result, bytes);
                let length = b.ins().ireduce(types::I32, capacity);
                b.ins().store(flags(), length, elements, 0);
                let tag = b.ins().iconst(types::I32, Element::Ref as i64 + 1);
                b.ins().store(flags(), tag, elements, 4);
                b.ins().store(flags(), elements, this, ELEMENTS);
                None
            }
            C::Add => {
                let size = b.ins().load(types::I64, flags(), this, SIZE);
                let needed = b.ins().iadd_imm_s(size, 1);
                let reserve = self
                    .module
                    .declare_func_in_func(self.collections().reserve, b.func);
                b.ins().call(reserve, &[this, needed, status, arena]);
                let thrown = b.ins().load(types::I32, flags(), status, 0);
                let propagate = b.create_block();
                let next = b.create_block();
                b.ins().brif(thrown, propagate, &[], next, &[]);
                b.switch_to_block(propagate);
                super::exceptions::unwind(b, result);
                b.switch_to_block(next);
                let elements = b.ins().load(types::I64, flags(), this, ELEMENTS);
                let at = slot(b, elements, size);
                b.ins().store(flags(), arguments[0], at, 0);
                b.ins().store(flags(), needed, this, SIZE);
                bump(b, this);
                Some(b.ins().iconst(types::I32, 1))
            }
            C::Get | C::Set => {
                let index = Self::check_index(b, this, arguments[0], status, result);
                let elements = b.ins().load(types::I64, flags(), this, ELEMENTS);
                let at = slot(b, elements, index);
                let old = b.ins().load(types::I64, flags(), at, 0);
                if call == C::Set {
                    b.ins().store(flags(), arguments[1], at, 0);
                }
                Some(old)
            }
            C::Remove => {
                let index = Self::check_index(b, this, arguments[0], status, result);
                let remove = self
                    .module
                    .declare_func_in_func(self.collections().remove, b.func);
                let removed = b.ins().call(remove, &[this, index]);
                Some(b.inst_results(removed)[0])
            }
            C::Size => {
                let size = b.ins().load(types::I64, flags(), this, SIZE);
                Some(b.ins().ireduce(types::I32, size))
            }
            C::IsEmpty => {
                let size = b.ins().load(types::I64, flags(), this, SIZE);
                let empty = b.ins().icmp_imm_s(IntCC::Equal, size, 0);
                Some(b.ins().uextend(types::I32, empty))
            }
            // The slots past the size are never read again, so they keep their values.
            C::Clear => {
                let zero = b.ins().iconst(types::I64, 0);
                b.ins().store(flags(), zero, this, SIZE);
                bump(b, this);
                None
            }
            C::Iterator => {
                let size = b.ins().iconst(types::I64, i64::from(ITERATOR_BYTES));
                let iterator = super::allocate(b, arena, status, result, size);
                let id = b.ins().iconst(types::I64, self.iterator_id);
                b.ins().store(flags(), id, iterator, 0);
                b.ins().store(flags(), this, iterator, LIST);
                let mods = b.ins().load(types::I64, flags(), this, MODS);
                b.ins().store(flags(), mods, iterator, EXPECTED);
                Some(iterator)
            }
            C::HasNext => {
                let list = b.ins().load(types::I64, flags(), this, LIST);
                let cursor = b.ins().load(types::I64, flags(), this, CURSOR);
                let size = b.ins().load(types::I64, flags(), list, SIZE);
                let more = b.ins().icmp(IntCC::NotEqual, cursor, size);
                Some(b.ins().uextend(types::I32, more))
            }
            C::Contains | C::IndexOf | C::RemoveObject => {
                let search = self.search.as_ref().ok_or("búsqueda")?.0;
                let search = self.module.declare_func_in_func(search, b.func);
                let found = b.ins().call(search, &[this, arguments[0], status, arena]);
                let index = b.inst_results(found)[0];
                super::propagate(b, status, result);
                let present = b
                    .ins()
                    .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, index, 0);
                match call {
                    C::Contains => Some(b.ins().uextend(types::I32, present)),
                    C::IndexOf => Some(b.ins().ireduce(types::I32, index)),
                    _ => {
                        let remove = b.create_block();
                        let joined = b.create_block();
                        let removed = b.append_block_param(joined, types::I32);
                        let zero = b.ins().iconst(types::I32, 0);
                        b.ins().brif(present, remove, &[], joined, &[zero.into()]);
                        b.switch_to_block(remove);
                        let helper = self
                            .module
                            .declare_func_in_func(self.collections().remove, b.func);
                        b.ins().call(helper, &[this, index]);
                        let one = b.ins().iconst(types::I32, 1);
                        b.ins().jump(joined, &[one.into()]);
                        b.switch_to_block(joined);
                        Some(removed)
                    }
                }
            }
            C::Next => {
                // A map's iterator walks a snapshot but fails as the map's own would.
                let map = b.ins().load(types::I64, flags(), this, MAP);
                let check = b.create_block();
                let checked = b.create_block();
                b.ins().brif(map, check, &[], checked, &[]);
                b.switch_to_block(check);
                let map_mods = b.ins().load(types::I64, flags(), map, MODS);
                let map_expected = b.ins().load(types::I64, flags(), this, MAP_EXPECTED);
                let map_changed = b.ins().icmp(IntCC::NotEqual, map_mods, map_expected);
                fail_if(b, map_changed, status, result, CONCURRENT_MODIFICATION);
                b.ins().jump(checked, &[]);
                b.switch_to_block(checked);
                let list = b.ins().load(types::I64, flags(), this, LIST);
                let mods = b.ins().load(types::I64, flags(), list, MODS);
                let expected = b.ins().load(types::I64, flags(), this, EXPECTED);
                let changed = b.ins().icmp(IntCC::NotEqual, mods, expected);
                fail_if(b, changed, status, result, CONCURRENT_MODIFICATION);
                let cursor = b.ins().load(types::I64, flags(), this, CURSOR);
                let size = b.ins().load(types::I64, flags(), list, SIZE);
                let past = b.ins().icmp(IntCC::SignedGreaterThanOrEqual, cursor, size);
                fail_if(b, past, status, result, NO_SUCH_ELEMENT);
                let next = b.ins().iadd_imm_s(cursor, 1);
                b.ins().store(flags(), next, this, CURSOR);
                b.ins().store(flags(), next, this, LAST);
                let elements = b.ins().load(types::I64, flags(), list, ELEMENTS);
                let at = slot(b, elements, cursor);
                let element = b.ins().load(types::I64, flags(), at, 0);
                // A map's snapshot holds nodes: its iterator returns their key or value.
                let from_map = b.create_block();
                let joined = b.create_block();
                let returned = b.append_block_param(joined, types::I64);
                b.ins().brif(map, from_map, &[], joined, &[element.into()]);
                b.switch_to_block(from_map);
                let kind = b.ins().load(types::I64, flags(), this, KIND);
                let key = b.ins().load(types::I64, flags(), element, super::maps::KEY);
                let value = b
                    .ins()
                    .load(types::I64, flags(), element, super::maps::VALUE);
                let is_key = b.ins().icmp_imm_s(IntCC::Equal, kind, super::maps::KEYS);
                let is_value = b.ins().icmp_imm_s(IntCC::Equal, kind, super::maps::VALUES);
                let chosen = b.ins().select(is_value, value, element);
                let chosen = b.ins().select(is_key, key, chosen);
                b.ins().jump(joined, &[chosen.into()]);
                b.switch_to_block(joined);
                Some(returned)
            }
            // `Itr.remove` and `HashIterator.remove`: once per `next`, after the same check.
            C::IteratorRemove => {
                let last = b.ins().load(types::I64, flags(), this, LAST);
                let none = b.ins().icmp_imm_s(IntCC::Equal, last, 0);
                fail_if(b, none, status, result, ILLEGAL_STATE);
                let index = b.ins().iadd_imm_s(last, -1);
                let zero = b.ins().iconst(types::I64, 0);
                let map = b.ins().load(types::I64, flags(), this, MAP);
                let of_map = b.create_block();
                let of_list = b.create_block();
                let done = b.create_block();
                b.ins().brif(map, of_map, &[], of_list, &[]);
                b.switch_to_block(of_map);
                let mods = b.ins().load(types::I64, flags(), map, MODS);
                let expected = b.ins().load(types::I64, flags(), this, MAP_EXPECTED);
                let changed = b.ins().icmp(IntCC::NotEqual, mods, expected);
                fail_if(b, changed, status, result, CONCURRENT_MODIFICATION);
                let list = b.ins().load(types::I64, flags(), this, LIST);
                let elements = b.ins().load(types::I64, flags(), list, ELEMENTS);
                let at = slot(b, elements, index);
                let node = b.ins().load(types::I64, flags(), at, 0);
                let key = b.ins().load(types::I64, flags(), node, super::maps::KEY);
                self.remove_key(b, map, key, status, arena, result)?;
                // `TreeMap.deleteEntry` moves the successor's mapping into a node with two
                // children; like `PrivateEntryIterator`, the walk then goes on from that node.
                let cursor = b.ins().load(types::I64, flags(), this, CURSOR);
                let size = b.ins().load(types::I64, flags(), list, SIZE);
                let more = b.ins().icmp(IntCC::SignedLessThan, cursor, size);
                let check = b.create_block();
                let moved = b.create_block();
                let settled = b.create_block();
                b.ins().brif(more, check, &[], settled, &[]);
                b.switch_to_block(check);
                let at = slot(b, elements, cursor);
                let following = b.ins().load(types::I64, flags(), at, 0);
                let theirs = b
                    .ins()
                    .load(types::I64, flags(), following, super::maps::KEY);
                let mine = b.ins().load(types::I64, flags(), node, super::maps::KEY);
                let same_key = b.ins().icmp(IntCC::Equal, theirs, mine);
                let other_node = b.ins().icmp(IntCC::NotEqual, following, node);
                let took = b.ins().band(same_key, other_node);
                b.ins().brif(took, moved, &[], settled, &[]);
                b.switch_to_block(moved);
                b.ins().store(flags(), node, at, 0);
                b.ins().jump(settled, &[]);
                b.switch_to_block(settled);
                let mods = b.ins().load(types::I64, flags(), map, MODS);
                b.ins().store(flags(), mods, this, MAP_EXPECTED);
                b.ins().jump(done, &[]);
                b.switch_to_block(of_list);
                let list = b.ins().load(types::I64, flags(), this, LIST);
                let mods = b.ins().load(types::I64, flags(), list, MODS);
                let expected = b.ins().load(types::I64, flags(), this, EXPECTED);
                let changed = b.ins().icmp(IntCC::NotEqual, mods, expected);
                fail_if(b, changed, status, result, CONCURRENT_MODIFICATION);
                let remove = self
                    .module
                    .declare_func_in_func(self.collections().remove, b.func);
                b.ins().call(remove, &[list, index]);
                b.ins().store(flags(), index, this, CURSOR);
                let mods = b.ins().load(types::I64, flags(), list, MODS);
                b.ins().store(flags(), mods, this, EXPECTED);
                b.ins().jump(done, &[]);
                b.switch_to_block(done);
                b.ins().store(flags(), zero, this, LAST);
                None
            }
        };
        Ok(value)
    }
}

/// Calls through `Collection` or `Iterable`, which a map's views share with the list.
pub(super) fn shared(member: &MemberRef<'_>) -> bool {
    matches!(
        member.class_name.as_ref(),
        "java/util/Collection" | "java/lang/Iterable"
    )
}

fn bump(b: &mut FunctionBuilder<'_>, list: Value) {
    let mods = b.ins().load(types::I64, MemFlagsData::new(), list, MODS);
    let mods = b.ins().iadd_imm_s(mods, 1);
    b.ins().store(MemFlagsData::new(), mods, list, MODS);
}

pub(super) fn fail_if(
    b: &mut FunctionBuilder<'_>,
    condition: Value,
    status: Value,
    result: Kind,
    code: i64,
) {
    let fail = b.create_block();
    let next = b.create_block();
    b.ins().brif(condition, fail, &[], next, &[]);
    b.switch_to_block(fail);
    super::throw(b, status, result, code);
    b.switch_to_block(next);
}
