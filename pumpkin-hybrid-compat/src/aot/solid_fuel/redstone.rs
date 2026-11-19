use super::bytecode;
use crate::Result;
use cafebabe::{bytecode::Opcode, constant_pool::MemberRef};
use cranelift_codegen::ir::{AbiParam, InstBuilder, UserFuncName, condcodes::IntCC, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use cranelift_object::ObjectModule;

const CLASS: &str = "reborncore/common/blockentity/RedstoneConfiguration";
pub(super) const ENTRY: &str = "reborncore/common/blockentity/RedstoneConfiguration.class";
pub(super) const SYMBOL: &str = "pumpkin_aot_reborn_redstone_active";
pub(super) type Active = unsafe extern "C" fn(i32, i32) -> i32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum RebornPowerMode {
    Ignored = 0,
    EnabledOn = 1,
    EnabledOff = 2,
}

impl RebornPowerMode {
    pub fn from_id(id: i32) -> Option<Self> {
        Some(match id {
            0 => Self::Ignored,
            1 => Self::EnabledOn,
            2 => Self::EnabledOff,
            _ => return None,
        })
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "IGNORED" => Self::Ignored,
            "ENABLED_ON" => Self::EnabledOn,
            "ENABLED_OFF" => Self::EnabledOff,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ignored => "IGNORED",
            Self::EnabledOn => "ENABLED_ON",
            Self::EnabledOff => "ENABLED_OFF",
        }
    }
}

pub(super) fn emit(object: &mut ObjectModule, bytes: &[u8]) -> Result<()> {
    use Opcode::*;
    let class = cafebabe::parse_class(bytes)?;
    let descriptor =
        format!("(L{CLASS}$Element;Lreborncore/common/blockentity/MachineBaseBlockEntity;)Z");
    let method = class
        .methods
        .iter()
        .find(|method| method.name == "isActive" && method.descriptor.to_string() == descriptor)
        .ok_or("RebornCore: falta RedstoneConfiguration.isActive")?;
    let code = &bytecode::code_body(method)?
        .bytecode
        .as_ref()
        .ok_or("RebornCore: falta el bytecode de redstone")?
        .opcodes;
    let at = |offset| {
        code.iter()
            .find_map(|(pc, opcode)| (*pc == offset).then_some(opcode))
    };
    let state_class = format!("{CLASS}$State");
    let state_ref = format!("L{state_class};");
    let state = |field: &MemberRef<'_>, name| {
        bytecode::matches_member(field, &state_class, &state_ref)
            && field.name_and_type.name == name
    };
    for (pc, matches) in [
        (
            7,
            matches!(at(7), Some(Getstatic(field)) if state(field, "IGNORED")),
        ),
        (10, matches!(at(10), Some(IfAcmpne(5)))),
        (13, matches!(at(13), Some(Iconst1))),
        (14, matches!(at(14), Some(Ireturn))),
        (
            23,
            matches!(at(23), Some(Invokevirtual(member))
            if bytecode::matches_member(member, "net/minecraft/world/level/Level", "(Lnet/minecraft/core/BlockPos;)Z")
                && member.name_and_type.name == "hasNeighborSignal"),
        ),
        (
            29,
            matches!(at(29), Some(Getstatic(field)) if state(field, "ENABLED_ON")),
        ),
        (32, matches!(at(32), Some(IfAcmpne(7)))),
        (46, matches!(at(46), Some(IfIcmpne(7)))),
        (49, matches!(at(49), Some(Iconst1))),
        (53, matches!(at(53), Some(Iconst0))),
    ] {
        if !matches {
            return Err(
                format!("{CLASS}.isActive@{pc}: predicado de redstone incompatible").into(),
            );
        }
    }

    let config = object.target_config();
    let mut ctx = object.make_context();
    ctx.func
        .signature
        .params
        .extend([AbiParam::new(types::I32); 2]);
    ctx.func.signature.returns.push(AbiParam::new(types::I32));
    let id = object.declare_function(SYMBOL, Linkage::Export, &ctx.func.signature)?;
    ctx.func.name = UserFuncName::user(0, id.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut front);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let &[mode, powered] = b.block_params(entry) else {
        unreachable!()
    };
    let ignored = b
        .ins()
        .icmp_imm_s(IntCC::Equal, mode, RebornPowerMode::Ignored as i64);
    let enabled_on = b
        .ins()
        .icmp_imm_s(IntCC::Equal, mode, RebornPowerMode::EnabledOn as i64);
    let powered = b.ins().icmp_imm_s(IntCC::NotEqual, powered, 0);
    let matches = b.ins().icmp(IntCC::Equal, enabled_on, powered);
    let active = b.ins().bor(ignored, matches);
    let value = b.ins().uextend(types::I32, active);
    b.ins().return_(&[value]);
    b.seal_all_blocks();
    b.finalize(config);
    object.define_function(id, &mut ctx)?;
    Ok(())
}
