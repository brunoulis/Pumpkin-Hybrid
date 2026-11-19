use super::{bytecode, digest, mixins, native, prepare_cached};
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
use cranelift_object::ObjectModule;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const CLASS: &str = "com/blamejared/clumps/mixin/MixinExperienceOrb";
const ENTRY: &str = "com/blamejared/clumps/mixin/MixinExperienceOrb.class";
const ACCESSOR: &str = "com/blamejared/clumps/mixin/ExperienceOrbAccess";
const ORB: &str = "net/minecraft/world/entity/ExperienceOrb";
const REFMAP: &str = "clumps.refmap.json";
const FABRIC_CLASS_HASH: &str = "2aee9c28327597f202c972b6956db94eefa7ea8c307f73081e6efe4d6d51473e";
const NEOFORGE_CLASS_HASH: &str =
    "19038a4d72b7e4e9cbed63bd6e7d951af254826b6f982997a8e5074bbde496d4";
const ACCESSOR_HASH: &str = "025fc078c74a4e64435cbe2bb59ff8f07e3b487eb11ff95a8b5545a09b5761c1";
const RESOLVE: &str = "clumps$resolve";
const SYMBOL: &str = "pumpkin_aot_clumps_resolve";
const MERGE: &str = "pumpkin_aot_clumps_merge";
const MEND: &str = "pumpkin_aot_clumps_mend";
const PLATFORM_SERVICE: &str = "META-INF/services/com.blamejared.clumps.platform.IPlatformHelper";
const FABRIC_PLATFORM: &[u8] = b"com.blamejared.clumps.platform.FabricPlatformHelper";
const NEOFORGE_PLATFORM: &[u8] = b"com.blamejared.clumps.platform.NeoForgePlatformHelper";
const NEOFORGE_EVENTS: &[u8] = b"com.blamejared.clumps.platform.NeoForgeEventHandler";
const EVENT_SERVICE: &str = "META-INF/services/com.blamejared.clumps.platform.IEventHelper";
const PLATFORM_INTERFACE: (&str, &str) = (
    "com/blamejared/clumps/platform/IPlatformHelper.class",
    "3eced8b2343116b3421d8ead6f7af328622123f754438551a2f657cc7c9e1622",
);

type Resolve = unsafe extern "C" fn(*const [i32; 2], usize, *mut i32) -> i32;
type Merge = unsafe extern "C" fn(*mut [i32; 2], usize, i32, i32, *mut i32) -> usize;

type Mend = unsafe extern "C" fn(i32, i32, *mut i32) -> i32;

pub struct PreparedClumps {
    function: Resolve,
    merge: Merge,
    mend: Mend,
    _library: libloading::Library,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedClumps {
    /// Compacts two orbs' combined pairs, and returns the retained age.
    pub fn merge(&self, entries: &mut Vec<[i32; 2]>, age: i32, other_age: i32) -> i32 {
        entries.sort_unstable_by_key(|pair| pair[0]);
        let mut retained_age = age;
        // SAFETY: emit_merge compacts the sorted pairs within the original slice
        // and writes exactly one i32 to retained_age.
        let len = unsafe {
            (self.merge)(
                entries.as_mut_ptr(),
                entries.len(),
                age,
                other_age,
                &mut retained_age,
            )
        };
        entries.truncate(len);
        retained_age
    }

    /// Returns the durability repaired and the XP consumed for a single Mending target.
    pub fn mend_step(&self, xp: i32, damage: i32) -> (i32, i32) {
        if xp <= 0 || damage <= 0 {
            return (0, 0);
        }
        let mut repaired = 0;
        // SAFETY: emit_mend writes one i32 and the positive XP keeps its divisor nonzero.
        let used = unsafe { (self.mend)(xp, damage, &mut repaired) };
        (repaired, used)
    }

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
    let ((library, function, merge, mend), module, cache_hit) = prepare_cached(
        jar,
        cache,
        concat!(include_str!("clumps.rs"), include_str!("mixins.rs")).as_bytes(),
        super::compile_only(|file| {
            let mut archive = zip::ZipArchive::new(file)?;
            let fabric = archive.index_for_name(mixins::FABRIC_METADATA).is_some();
            let neoforge = archive.index_for_name(mixins::NEOFORGE_METADATA).is_some();
            if fabric == neoforge || archive.index_for_name("META-INF/mods.toml").is_some() {
                return Err(
                    "Clumps: se esperaba un descriptor exclusivo de Fabric o NeoForge".into(),
                );
            }
            let (configs, class_hash, platform, profile) = if fabric {
                (
                    mixins::fabric_server_configs(&mut archive, "clumps", "26.3.2", "26.3"),
                    FABRIC_CLASS_HASH,
                    FABRIC_PLATFORM,
                    "Clumps Fabric 26.3.2",
                )
            } else {
                (
                    mixins::neoforge_clumps_configs(&mut archive),
                    NEOFORGE_CLASS_HASH,
                    NEOFORGE_PLATFORM,
                    "Clumps NeoForge 26.3.2",
                )
            };
            let configs = configs.map_err(|error| format!("{profile}: {error}"))?;
            let bytes = orb_mixin(&mut archive, &configs, class_hash, profile)?;
            if bytecode::read_entry(&mut archive, PLATFORM_SERVICE, 256)?.trim_ascii() != platform {
                return Err(format!("{profile}: proveedor de Mending incompatible").into());
            }
            check_class(&mut archive, PLATFORM_INTERFACE, profile)?;
            if fabric {
                check_class(
                    &mut archive,
                    (
                        "com/blamejared/clumps/platform/FabricPlatformHelper.class",
                        "00b686ce8a02c047f60fbfb0dd98ccc24a4293f0e4cf9535e6e7a059971e4c34",
                    ),
                    profile,
                )?;
            } else {
                if bytecode::read_entry(&mut archive, EVENT_SERVICE, 256)?.trim_ascii()
                    != NEOFORGE_EVENTS
                {
                    return Err(format!("{profile}: proveedor de eventos incompatible").into());
                }
                for entry in [
                    (
                        "com/blamejared/clumps/platform/NeoForgePlatformHelper.class",
                        "605a5bda9886b305e8905b5e2bb8286ab2af113461ff880b07610f6486b4b384",
                    ),
                    (
                        "com/blamejared/clumps/platform/NeoForgeEventHandler.class",
                        "a7e92216e2ac94e1abb88105b6049f0de0374a828171481dbae195d370fde580",
                    ),
                    (
                        "com/blamejared/clumps/Clumps.class",
                        "65d4eb4dd9f83b16841f87e0abcc3685828ff9d9abedd937d742f7a71afc2053",
                    ),
                ] {
                    check_class(&mut archive, entry, profile)?;
                }
            }
            Ok(bytes)
        }),
        emit,
        |path, _| {
            let library = native::load_library(path)?;
            // SAFETY: the emitter exports these symbols with the declared signatures.
            let (function, merge, mend) = unsafe {
                (
                    *library.get::<Resolve>(SYMBOL.as_bytes())?,
                    *library.get::<Merge>(MERGE.as_bytes())?,
                    *library.get::<Mend>(MEND.as_bytes())?,
                )
            };
            Ok((library, function, merge, mend))
        },
    )?;
    Ok(PreparedClumps {
        function,
        merge,
        mend,
        _library: library,
        module,
        cache_hit,
    })
}

fn check_class(
    archive: &mut zip::ZipArchive<impl std::io::Read + std::io::Seek>,
    (entry, hash): (&str, &str),
    profile: &str,
) -> Result<()> {
    let class = bytecode::read_entry(archive, entry, 16 * 1024)?;
    if digest(class.as_slice())? != hash {
        return Err(format!("{profile}: {entry} fuera del perfil AOT").into());
    }
    Ok(())
}

fn orb_mixin(
    archive: &mut zip::ZipArchive<impl std::io::Read + std::io::Seek>,
    configs: &[mixins::ServerConfig],
    class_hash: &str,
    profile: &str,
) -> Result<Vec<u8>> {
    let [config] = configs else {
        return Err(
            format!("{profile}: se esperaba una configuración Mixin activa en servidor").into(),
        );
    };
    let settings = &config.options;
    if !settings.required
        || settings.min_version != "0.8"
        || settings.compatibility_level != "JAVA_18"
        || settings.injectors.default_require != 1
    {
        return Err(format!(
            "Clumps: {} tiene opciones Mixin fuera del perfil Mojang 26.3",
            config.path
        )
        .into());
    }
    // The pinned original names this resource but ships without it. Its targets are in Mojang mappings.
    if settings.refmap.as_deref() != Some(REFMAP) || archive.index_for_name(REFMAP).is_some() {
        return Err(format!("Clumps: {} declara un refmap distinto del original o incluye {REFMAP}; el perfil 26.3 usa nombres Mojang", config.path).into());
    }
    let find = |required: &str| {
        config
            .classes
            .iter()
            .find(|name| *name == required)
            .ok_or_else(|| format!("Clumps: {} no activa {required} en servidor", config.path))
    };
    let class = find(CLASS)?;
    let accessor = find(ACCESSOR)?;
    if config.classes.len() != 2 {
        return Err(format!(
            "Clumps: {} activa Mixins de servidor adicionales",
            config.path
        )
        .into());
    }
    let mut read = |name: &str, expected_hash| -> Result<Vec<u8>> {
        let entry = format!("{name}.class");
        let bytes = bytecode::read_entry(archive, &entry, 128 * 1024)
            .map_err(|error| format!("Clumps: {} → {entry}: {error}", config.path))?;
        // shortcut: the host supplies the hooks for these two named classes.
        if digest(bytes.as_slice())? != expected_hash {
            return Err(format!("{profile}: {entry} fuera del perfil AOT").into());
        }
        mixins::check_named_target(&cafebabe::parse_class(&bytes)?, name, ORB)?;
        Ok(bytes)
    };
    read(accessor, ACCESSOR_HASH)?;
    read(class, class_hash)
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
    method: &str,
    opcode: Option<&Opcode<'_>>,
    descriptor: &str,
    offset: usize,
) -> Result<&'a MethodHandle<'a>> {
    let reject = || format!("{ENTRY}.{method}@{offset}: lambda fuera del perfil AOT");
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
    let mapper = lambda_target(
        &class,
        RESOLVE,
        at(15),
        "()Ljava/util/function/Function;",
        15,
    )?;
    let map_descriptor = "(Ljava/util/Map$Entry;)Ljava/lang/Integer;";
    if mapper.class_name != CLASS || mapper.member_ref.descriptor != map_descriptor {
        return Err(format!("{ENTRY}.{RESOLVE}@15: mapeador incompatible").into());
    }
    let map = method(&class, &mapper.member_ref.name, map_descriptor)?;
    if !map.iter().any(|op| matches!(op, (24, Opcode::Imul))) {
        return Err(format!("{ENTRY}.{}@24: se esperaba imul", mapper.member_ref.name).into());
    }

    let merge = method(
        &class,
        "merge",
        "(Lnet/minecraft/world/entity/ExperienceOrb;Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfo;)V",
    )?;
    let award = method(
        &class,
        "tryMergeToExisting",
        "(Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/phys/Vec3;ILorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V",
    )?;
    let award_at = |offset| {
        award
            .iter()
            .find_map(|(n, op)| (*n == offset).then_some(op))
    };
    if ![1, 2, 3]
        .into_iter()
        .all(|offset| matches!(award_at(offset), Some(Opcode::Dconst1)))
        || !matches!(award_at(4), Some(Opcode::Invokestatic(member))
            if bytecode::matches_member(member, "net/minecraft/world/phys/AABB", "(Lnet/minecraft/world/phys/Vec3;DDD)Lnet/minecraft/world/phys/AABB;")
                && member.name_and_type.name == "ofSize")
    {
        return Err(format!("{ENTRY}.tryMergeToExisting@4: se esperaba un cubo unitario").into());
    }
    if !matches!(award_at(199), Some(Opcode::Iconst0))
        || !matches!(award_at(200), Some(Opcode::Invokeinterface(member, 2))
            if bytecode::matches_member(member, "com/blamejared/clumps/mixin/ExperienceOrbAccess", "(I)V")
                && member.name_and_type.name == "clumps$setAge")
    {
        return Err(
            format!("{ENTRY}.tryMergeToExisting@200: se esperaba reiniciar la edad").into(),
        );
    }
    let mend = method(
        &class,
        "lambda$clumps$repairPlayerItems$0",
        "(Lnet/minecraft/server/level/ServerPlayer;ILnet/minecraft/world/item/enchantment/EnchantedItemInUse;)Ljava/lang/Integer;",
    )?;
    let mend_at = |offset| mend.iter().find_map(|(n, op)| (*n == offset).then_some(op));
    if !matches!(mend_at(38), Some(Opcode::Invokestatic(member))
            if bytecode::matches_member(member, "java/lang/Math", "(II)I") && member.name_and_type.name == "min")
        || !matches!(mend_at(65), Some(Opcode::Imul))
        || !matches!(mend_at(68), Some(Opcode::Idiv))
        || !matches!(mend_at(69), Some(Opcode::Isub))
    {
        return Err(format!(
            "{ENTRY}.lambda$clumps$repairPlayerItems$0@65: cálculo de Mending incompatible"
        )
        .into());
    }
    let math_min = merge.iter().any(|(offset, op)| {
        *offset == 65
            && matches!(op, Opcode::Invokestatic(member)
            if bytecode::matches_member(member, "java/lang/Math", "(II)I")
            && member.name_and_type.name == "min")
    });
    if !math_min {
        return Err(format!("{ENTRY}.merge@65: se esperaba Math.min(II)I").into());
    }
    for (name, offset, opcode) in [
        (RESOLVE, 25, at(25)),
        (
            "merge",
            110,
            merge.iter().find_map(|(n, op)| (*n == 110).then_some(op)),
        ),
        ("tryMergeToExisting", 128, award_at(128)),
    ] {
        let combine = lambda_target(
            &class,
            name,
            opcode,
            "()Ljava/util/function/BinaryOperator;",
            offset,
        )?;
        if combine.class_name != "java/lang/Integer"
            || combine.member_ref.name != "sum"
            || combine.member_ref.descriptor != "(II)I"
        {
            return Err(format!("{ENTRY}.{name}@{offset}: se esperaba Integer.sum(II)I").into());
        }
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
    emit_merge(&mut object)?;
    emit_mend(&mut object)?;
    Ok(object.finish().emit()?)
}

fn emit_mend(object: &mut ObjectModule) -> Result<()> {
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([types::I32, types::I32, pointer].map(AbiParam::new));
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let function = object.declare_function(MEND, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, function.as_u32());
    let mut frontend = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut frontend);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let &[xp, damage, out] = b.block_params(entry) else {
        unreachable!()
    };
    // Fabric supplies a ratio of 1 and vanilla Mending multiplies the converted amount by 2.
    let input = b.ins().fcvt_from_sint(types::F32, xp);
    let two = b.ins().f32const(2.0);
    let scaled = b.ins().fmul(input, two);
    let possible = b.ins().fcvt_to_sint_sat(types::I32, scaled);
    let repaired = b.ins().smin(possible, damage);
    let product = b.ins().imul(repaired, xp);
    let spent = b.ins().sdiv(product, possible);
    b.ins().store(MemFlagsData::new(), repaired, out, 0);
    b.ins().return_(&[spent]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut ctx)?;
    Ok(())
}

fn emit_merge(object: &mut ObjectModule) -> Result<()> {
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([pointer, pointer, types::I32, types::I32, pointer].map(AbiParam::new));
    ctx.func.signature.returns.push(AbiParam::new(pointer));
    let function = object.declare_function(MERGE, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, function.as_u32());
    let mut frontend = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut frontend);
    let entry = b.create_block();
    let empty = b.create_block();
    let first = b.create_block();
    let group = b.create_block();
    let read = b.create_block();
    let same = b.create_block();
    let next = b.create_block();
    let finish = b.create_block();
    b.append_block_params_for_function_params(entry);
    for ty in [pointer, pointer, pointer, types::I32, types::I32] {
        b.append_block_param(group, ty);
    }
    let mem = MemFlagsData::new();
    let stride = std::mem::size_of::<[i32; 2]>() as i64;
    b.switch_to_block(entry);
    let &[start, count, age, other_age, age_out] = b.block_params(entry) else {
        unreachable!()
    };
    let is_younger = b.ins().icmp(IntCC::SignedLessThan, age, other_age);
    let retained = b.ins().select(is_younger, age, other_age);
    b.ins().store(mem, retained, age_out, 0);
    b.ins().brif(count, first, &[], empty, &[]);

    b.switch_to_block(empty);
    b.ins().return_(&[count]);

    b.switch_to_block(first);
    let key = b.ins().load(types::I32, mem, start, 0);
    let value = b.ins().load(types::I32, mem, start, 4);
    let cursor = b.ins().iadd_imm_u(start, stride);
    let remaining = b.ins().iadd_imm_s(count, -1);
    b.ins().jump(
        group,
        &[
            cursor.into(),
            start.into(),
            remaining.into(),
            key.into(),
            value.into(),
        ],
    );

    b.switch_to_block(group);
    let &[cursor, output, remaining, key, value] = b.block_params(group) else {
        unreachable!()
    };
    b.ins().brif(remaining, read, &[], finish, &[]);

    b.switch_to_block(read);
    let other_key = b.ins().load(types::I32, mem, cursor, 0);
    let other_value = b.ins().load(types::I32, mem, cursor, 4);
    let cursor = b.ins().iadd_imm_u(cursor, stride);
    let remaining = b.ins().iadd_imm_s(remaining, -1);
    let equal = b.ins().icmp(IntCC::Equal, key, other_key);
    b.ins().brif(equal, same, &[], next, &[]);

    b.switch_to_block(same);
    let total = b.ins().iadd(value, other_value);
    b.ins().jump(
        group,
        &[
            cursor.into(),
            output.into(),
            remaining.into(),
            key.into(),
            total.into(),
        ],
    );

    b.switch_to_block(next);
    b.ins().store(mem, key, output, 0);
    b.ins().store(mem, value, output, 4);
    let following = b.ins().iadd_imm_u(output, stride);
    b.ins().jump(
        group,
        &[
            cursor.into(),
            following.into(),
            remaining.into(),
            other_key.into(),
            other_value.into(),
        ],
    );

    b.switch_to_block(finish);
    b.ins().store(mem, key, output, 0);
    b.ins().store(mem, value, output, 4);
    let bytes_written_before_last = b.ins().isub(output, start);
    let pairs_before_last = b.ins().ushr_imm_u(
        bytes_written_before_last,
        i64::from(stride.trailing_zeros()),
    );
    let len = b.ins().iadd_imm_u(pairs_before_last, 1);
    b.ins().return_(&[len]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut ctx)?;
    Ok(())
}
