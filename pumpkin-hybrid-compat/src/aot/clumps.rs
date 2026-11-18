use super::{bytecode, digest, native, prepare_cached};
use crate::Result;
use cafebabe::{
    ClassFile,
    attributes::AttributeData,
    bytecode::Opcode,
    constant_pool::{BootstrapArgument, MethodHandle, ReferenceKind},
};
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, MemFlagsData, UserFuncName, condcodes::IntCC, types},
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const CLASS: &str = "com/blamejared/clumps/mixin/MixinExperienceOrb";
const ENTRY: &str = "com/blamejared/clumps/mixin/MixinExperienceOrb.class";
const CLASS_HASH: &str = "2aee9c28327597f202c972b6956db94eefa7ea8c307f73081e6efe4d6d51473e";
const RESOLVE: &str = "clumps$resolve";
const SYMBOL: &str = "pumpkin_aot_clumps_resolve";

type Resolve = unsafe extern "C" fn(*const [i32; 2], usize, *mut i32) -> i32;

pub struct PreparedClumps {
    function: Resolve,
    _library: libloading::Library,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedClumps {
    /// Resolves the supplied `[orb value, count]` pairs.
    /// To reproduce an initialized Java map, pass its distinct entries.
    pub fn resolve(&self, entries: &[[i32; 2]]) -> (i32, bool) {
        let mut total = 0;
        // SAFETY: emit reads exactly entries.len() pairs, and writes one i32.
        let positive = unsafe { (self.function)(entries.as_ptr(), entries.len(), &mut total) };
        (total, positive != 0)
    }
}

pub fn prepare_clumps(jar: &Path, cache: &Path) -> Result<PreparedClumps> {
    let ((library, function), module, cache_hit) = prepare_cached(
        jar,
        cache,
        include_bytes!("clumps.rs"),
        |file| {
            let mut archive = zip::ZipArchive::new(file)?;
            let bytes = bytecode::read_entry(&mut archive, ENTRY, 128 * 1024)?;
            // shortcut: pin the class while method and Mixin linking are specialized.
            if digest(bytes.as_slice())? != CLASS_HASH {
                return Err(format!("Clumps Fabric 26.3.2: {ENTRY} fuera del perfil AOT").into());
            }
            Ok(bytes)
        },
        emit,
        |path, _| {
            let library = native::load_library(path)?;
            // SAFETY: emit creates this symbol with the exact signature of Resolve.
            let function = unsafe { *library.get::<Resolve>(SYMBOL.as_bytes())? };
            Ok((library, function))
        },
    )?;
    Ok(PreparedClumps {
        function,
        _library: library,
        module,
        cache_hit,
    })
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
        .ok_or_else(|| format!("{ENTRY}: falta {name}{descriptor}"))?;
    let body = bytecode::code_body(method)?;
    let code = body
        .bytecode
        .as_ref()
        .ok_or_else(|| format!("{ENTRY}.{name}: falta el bytecode"))?;
    Ok(&code.opcodes)
}

fn lambda_target<'a>(
    class: &'a ClassFile<'_>,
    opcode: Option<&Opcode<'_>>,
    descriptor: &str,
    offset: usize,
) -> Result<&'a MethodHandle<'a>> {
    let reject = || format!("{ENTRY}.{RESOLVE}@{offset}: lambda fuera del perfil AOT");
    let Some(Opcode::Invokedynamic(call)) = opcode else {
        return Err(reject().into());
    };
    if call.name_and_type.name != "apply" || call.name_and_type.descriptor != descriptor {
        return Err(reject().into());
    }
    let bootstrap = class
        .attributes
        .iter()
        .find_map(|attr| {
            let AttributeData::BootstrapMethods(entries) = &attr.data else {
                return None;
            };
            entries.get(usize::from(call.attr_index))
        })
        .ok_or_else(reject)?;
    let [_, BootstrapArgument::MethodHandle(target), _] = bootstrap.arguments.as_slice() else {
        return Err(reject().into());
    };
    if !matches!(bootstrap.method.kind, ReferenceKind::InvokeStatic)
        || bootstrap.method.class_name != "java/lang/invoke/LambdaMetafactory"
        || bootstrap.method.member_ref.name != "metafactory"
        || !matches!(target.kind, ReferenceKind::InvokeStatic)
    {
        return Err(reject().into());
    }
    Ok(target)
}

fn lower(bytes: &[u8]) -> Result<i64> {
    let class = cafebabe::parse_class(bytes)?;
    let code = method(&class, RESOLVE, "()Z")?;
    let at = |offset| code.iter().find_map(|(n, op)| (*n == offset).then_some(op));
    let mapper = lambda_target(&class, at(15), "()Ljava/util/function/Function;", 15)?;
    let map_descriptor = "(Ljava/util/Map$Entry;)Ljava/lang/Integer;";
    if mapper.class_name != CLASS || mapper.member_ref.descriptor != map_descriptor {
        return Err(format!("{ENTRY}.{RESOLVE}@15: mapeador incompatible").into());
    }
    let map = method(&class, &mapper.member_ref.name, map_descriptor)?;
    if !map.iter().any(|op| matches!(op, (24, Opcode::Imul))) {
        return Err(format!("{ENTRY}.{}@24: se esperaba imul", mapper.member_ref.name).into());
    }

    let combine = lambda_target(&class, at(25), "()Ljava/util/function/BinaryOperator;", 25)?;
    if combine.class_name != "java/lang/Integer"
        || combine.member_ref.name != "sum"
        || combine.member_ref.descriptor != "(II)I"
    {
        return Err(format!("{ENTRY}.{RESOLVE}@25: se esperaba Integer.sum(II)I").into());
    }
    if !matches!(at(55), Some(Opcode::Ifle(_))) {
        return Err(format!("{ENTRY}.{RESOLVE}@55: comparación incompatible").into());
    }
    match at(35) {
        Some(Opcode::Iconst1) => Ok(1),
        _ => Err(format!("{ENTRY}.{RESOLVE}@35: valor de orElse incompatible").into()),
    }
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    let empty = lower(bytes)?;
    let mut object = native::new_module(target)?;
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([pointer; 3].map(AbiParam::new));
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let function = object.declare_function(SYMBOL, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, function.as_u32());
    let mut frontend = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut frontend);
    let entry = b.create_block();
    let next = b.create_block();
    let finish = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.append_block_param(next, pointer);
    b.append_block_param(next, pointer);
    b.append_block_param(next, types::I32);
    b.append_block_param(finish, types::I32);

    b.switch_to_block(entry);
    let &[entries, count, out] = b.block_params(entry) else {
        unreachable!()
    };
    let default = b.ins().iconst(types::I32, empty);
    let zero = b.ins().iconst(types::I32, 0);
    b.ins().brif(
        count,
        next,
        &[entries.into(), count.into(), zero.into()],
        finish,
        &[default.into()],
    );

    b.switch_to_block(next);
    let &[pair, remaining, acc] = b.block_params(next) else {
        unreachable!()
    };
    let value = b.ins().load(types::I32, MemFlagsData::new(), pair, 0);
    let frequency = b.ins().load(types::I32, MemFlagsData::new(), pair, 4);
    let product = b.ins().imul(value, frequency);
    let sum = b.ins().iadd(acc, product);
    let following = b.ins().iadd_imm_u(pair, 8);
    let left = b.ins().iadd_imm_s(remaining, -1);
    b.ins().brif(
        left,
        next,
        &[following.into(), left.into(), sum.into()],
        finish,
        &[sum.into()],
    );

    b.switch_to_block(finish);
    let total = b.block_params(finish)[0];
    b.ins().store(MemFlagsData::new(), total, out, 0);
    let positive = b.ins().icmp_imm_s(IntCC::SignedGreaterThan, total, 0);
    let positive = b.ins().uextend(types::I32, positive);
    b.ins().return_(&[positive]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut ctx)?;
    Ok(object.finish().emit()?)
}
