use super::{bytecode, digest, native, prepare_cached};
use crate::Result;
use cafebabe::{
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable},
};
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, UserFuncName, condcodes::IntCC, types},
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use std::{
    ffi::c_void,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

const JAR_HASH: &str = "f3085ee64a1f842c0a41921ee06624612e4100bd7aed8aa78c2e9119440914d1";
const LISTENER: &str = "net/jadedmc/commandblocker/listeners/PlayerCommandPreprocessListener.class";
const SYMBOL: &str = "pumpkin_aot_block_command";

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum CommandFilterMode {
    Blacklist = 1,
    Whitelist = 2,
}

type MatchRule = unsafe extern "C" fn(*const c_void, u32, i32) -> i32;
type Filter = unsafe extern "C" fn(*const c_void, MatchRule, i32, i32, u32) -> i32;

struct Loaded {
    filter: Filter,
    delimiter: char,
    bypass: String,
    _library: libloading::Library,
}

pub struct PreparedCommandBlocker {
    loaded: Loaded,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedCommandBlocker {
    pub fn bypass_permission(&self) -> &str {
        &self.loaded.bypass
    }

    /// The packet body omits the initial slash, and configuration rules may include it.
    pub fn blocks(
        &self,
        mode: CommandFilterMode,
        bypass: bool,
        command: &str,
        rules: &[String],
    ) -> bool {
        let delimiter = self.loaded.delimiter;
        let label = command.split(delimiter).next().unwrap_or(command);
        let context = Rules {
            rules,
            command,
            label,
            delimiter,
        };
        // SAFETY: emit defines this function and calls match_rule only during this invocation.
        let status = unsafe {
            (self.loaded.filter)(
                (&context as *const Rules<'_>).cast(),
                match_rule,
                mode as i32,
                i32::from(bypass),
                u32::try_from(rules.len()).unwrap_or(u32::MAX),
            )
        };
        status != 0
    }
}

struct Rules<'a> {
    rules: &'a [String],
    command: &'a str,
    label: &'a str,
    delimiter: char,
}

unsafe extern "C" fn match_rule(ctx: *const c_void, index: u32, whole: i32) -> i32 {
    // SAFETY: blocks provides this Rules value for synchronous use.
    let context = unsafe { &*ctx.cast::<Rules<'_>>() };
    let Some(rule) = context.rules.get(index as usize) else {
        return 0;
    };
    let rule = rule.as_str();
    let rule = rule.strip_prefix('/').unwrap_or(rule);
    if whole == 0 {
        return i32::from(context.label.eq_ignore_ascii_case(rule));
    }
    i32::from(
        rule.contains(context.delimiter)
            && context
                .command
                .split_at_checked(rule.len())
                .is_some_and(|(prefix, rest)| {
                    prefix.eq_ignore_ascii_case(rule)
                        && (rest.is_empty() || rest.starts_with(context.delimiter))
                }),
    )
}

pub fn prepare_command_blocker(jar: &Path, cache: &Path) -> Result<PreparedCommandBlocker> {
    let (loaded, module, cache_hit) = prepare_cached(
        jar,
        cache,
        include_bytes!("command_blocker.rs"),
        |file, _| {
            let mut bytes = Vec::new();
            file.take(2 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
            // shortcut: the listener and its config/lifecycle dependencies are fixed to this release.
            if digest(bytes.as_slice())? != JAR_HASH {
                return Err("Se esperaba el JAR original CommandBlocker 1.7.2".into());
            }
            let mut jar = zip::ZipArchive::new(Cursor::new(bytes))?;
            bytecode::read_entry(&mut jar, LISTENER, 64 * 1024)
        },
        emit,
        |path, bytes| {
            let profile = read_listener(bytes)?;
            let library = native::load_library(path)?;
            // SAFETY: emit generates this symbol with the Filter signature.
            let filter = unsafe { *library.get::<Filter>(SYMBOL.as_bytes())? };
            Ok(Loaded {
                filter,
                delimiter: profile.delimiter,
                bypass: profile.bypass,
                _library: library,
            })
        },
    )?;
    Ok(PreparedCommandBlocker {
        loaded,
        module,
        cache_hit,
    })
}

struct Listener {
    delimiter: char,
    bypass: String,
    cancel: i64,
}

fn read_listener(bytes: &[u8]) -> Result<Listener> {
    let class = cafebabe::parse_class(bytes)?;
    let code = |name| {
        let method = class
            .methods
            .iter()
            .find(|method| method.name == name)
            .ok_or_else(|| format!("{LISTENER}: falta {name}"))?;
        let body = bytecode::code_body(method)?;
        Ok::<_, Box<dyn std::error::Error>>(
            &body
                .bytecode
                .as_ref()
                .ok_or("Falta bytecode de CommandBlocker")?
                .opcodes,
        )
    };
    let preprocess = code("onCommandPreprocess")?;
    let string = |offset| match preprocess.iter().find(|(at, _)| *at == offset) {
        Some((_, Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::String(s))))) => {
            Ok(s.as_ref())
        }
        _ => Err(format!(
            "CommandBlocker.onCommandPreprocess@{offset}: literal no admitido"
        )),
    };
    let delimiter = string(49)?
        .chars()
        .next()
        .filter(|ch| ch.is_ascii())
        .ok_or("Separador de CommandBlocker no admitido")?;
    let bypass = string(34)?.to_owned();
    let cancel = match code("blockCommand")?.get(1) {
        Some((1, Opcode::Iconst1)) => 1,
        Some((1, Opcode::Iconst0)) => 0,
        _ => return Err("CommandBlocker.blockCommand@1: valor de cancelación incompatible".into()),
    };
    Ok(Listener {
        delimiter,
        bypass,
        cancel,
    })
}

fn emit(bytes: &[u8], target: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    let profile = read_listener(bytes)?;
    let mut object = native::new_module(target)?;
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut context = object.make_context();
    context
        .func
        .signature
        .params
        .extend([pointer, pointer, types::I32, types::I32, types::I32].map(AbiParam::new));
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(types::I32));
    let function = object.declare_function(SYMBOL, Linkage::Export, &context.func.signature)?;
    context.func.name = UserFuncName::user(0, function.as_u32());
    let mut matcher = object.make_signature();
    matcher
        .params
        .extend([pointer, types::I32, types::I32].map(AbiParam::new));
    matcher.returns.push(AbiParam::new(types::I32));

    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut context.func, &mut front);
    let start = b.create_block();
    let check = b.create_block();
    let label = b.create_block();
    let prefix = b.create_block();
    let advance = b.create_block();
    let matched = b.create_block();
    let exhausted = b.create_block();
    let finish = b.create_block();
    let index = b.append_block_param(check, types::I32);
    let result = b.append_block_param(finish, types::I32);
    b.append_block_params_for_function_params(start);
    b.switch_to_block(start);
    let values = b.block_params(start);
    let [ctx, callback, mode, bypass, count] = values else {
        return Err("Firma incompatible del filtro AOT".into());
    };
    let (ctx, callback, mode, bypass, count) = (*ctx, *callback, *mode, *bypass, *count);
    let matcher = b.import_signature(matcher);
    let blacklist = b
        .ins()
        .icmp_imm_s(IntCC::Equal, mode, CommandFilterMode::Blacklist as i64);
    let whitelist = b
        .ins()
        .icmp_imm_s(IntCC::Equal, mode, CommandFilterMode::Whitelist as i64);
    let active = b.ins().bor(blacklist, whitelist);
    let applies = b.ins().icmp_imm_s(IntCC::Equal, bypass, 0);
    let filter = b.ins().band(active, applies);
    let zero = b.ins().iconst(types::I32, 0);
    let one = b.ins().iconst(types::I32, 1);
    let cancel = b.ins().iconst(types::I32, profile.cancel);
    b.ins()
        .brif(filter, check, &[zero.into()], finish, &[zero.into()]);

    b.switch_to_block(check);
    let more = b.ins().icmp(IntCC::UnsignedLessThan, index, count);
    b.ins().brif(more, label, &[], exhausted, &[]);

    b.switch_to_block(label);
    let call = b
        .ins()
        .call_indirect(matcher, callback, &[ctx, index, zero]);
    let name_match = b.inst_results(call)[0];
    let by_name = b.ins().icmp_imm_s(IntCC::NotEqual, name_match, 0);
    let no_match = b.create_block();
    b.ins().brif(by_name, matched, &[], no_match, &[]);
    b.switch_to_block(no_match);
    b.ins().brif(blacklist, prefix, &[], advance, &[]);

    b.switch_to_block(prefix);
    let call = b.ins().call_indirect(matcher, callback, &[ctx, index, one]);
    let prefix_match = b.inst_results(call)[0];
    let by_prefix = b.ins().icmp_imm_s(IntCC::NotEqual, prefix_match, 0);
    b.ins().brif(by_prefix, matched, &[], advance, &[]);

    b.switch_to_block(advance);
    let next = b.ins().iadd_imm_s(index, 1);
    b.ins().jump(check, &[next.into()]);

    b.switch_to_block(matched);
    let matched_status = b.ins().select(blacklist, cancel, zero);
    b.ins().jump(finish, &[matched_status.into()]);

    b.switch_to_block(exhausted);
    let exhausted_status = b.ins().select(whitelist, cancel, zero);
    b.ins().jump(finish, &[exhausted_status.into()]);

    b.switch_to_block(finish);
    b.ins().return_(&[result]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(function, &mut context)?;
    Ok(object.finish().emit()?)
}
