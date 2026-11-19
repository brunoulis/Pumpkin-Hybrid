use crate::Result;
use cafebabe::bytecode::Opcode;
use std::collections::BTreeSet;

pub(super) type Instruction<'a> = (usize, Opcode<'a>);

pub(super) struct BasicBlock<'a, 'bytes> {
    pub(super) code: &'a [Instruction<'bytes>],
    pub(super) next: [Option<usize>; 2],
}

#[derive(Clone, Copy)]
pub(super) enum Transfer {
    Fallthrough,
    Jump(i32),
    Conditional(i32),
    Exit,
}

pub(super) fn blocks<'a, 'bytes>(
    code: &'a [Instruction<'bytes>],
    classify: impl Fn(&Opcode<'_>) -> Transfer,
) -> Result<Vec<BasicBlock<'a, 'bytes>>> {
    if code.is_empty() || code.len() > 512 {
        return Err("Número de instrucciones fuera del perfil AOT".into());
    }
    let jump = |offset: usize, delta: i32| {
        offset
            .checked_add_signed(delta as isize)
            .and_then(|dest| code.binary_search_by_key(&dest, |step| step.0).ok())
            .ok_or_else(|| format!("bytecode @{offset}: destino de salto inválido"))
    };
    let mut starts = BTreeSet::from([0]);
    for (index, (offset, opcode)) in code.iter().enumerate() {
        let transfer = classify(opcode);
        if let Transfer::Jump(delta) | Transfer::Conditional(delta) = transfer {
            starts.insert(jump(*offset, delta)?);
        }
        if !matches!(transfer, Transfer::Fallthrough) && index + 1 < code.len() {
            starts.insert(index + 1);
        }
    }
    let starts: Vec<_> = starts.into_iter().collect();
    starts
        .iter()
        .enumerate()
        .map(|(index, start)| {
            let following = (index + 1 < starts.len()).then_some(index + 1);
            let end = following.map_or(code.len(), |next| starts[next]);
            let instructions = &code[*start..end];
            let (offset, opcode) = &code[end - 1];
            let transfer = classify(opcode);
            let next = if let Transfer::Jump(delta) | Transfer::Conditional(delta) = transfer {
                let destination = jump(*offset, delta)?;
                let target = starts
                    .binary_search(&destination)
                    .map_err(|_| "Falta el bloque de salto")?;
                let fallthrough = match transfer {
                    Transfer::Jump(_) => None,
                    _ => Some(
                        following
                            .ok_or_else(|| format!("bytecode @{offset}: rama sin continuación"))?,
                    ),
                };
                [Some(target), fallthrough]
            } else if matches!(transfer, Transfer::Exit) {
                [None, None]
            } else {
                [
                    Some(
                        following
                            .ok_or_else(|| format!("bytecode @{offset}: método sin retorno"))?,
                    ),
                    None,
                ]
            };
            Ok(BasicBlock {
                code: instructions,
                next,
            })
        })
        .collect()
}

pub(super) fn verify_locals(
    blocks: &[BasicBlock<'_, '_>],
    local_count: usize,
    initial_mask: u16,
    declaration: impl Fn(usize) -> Option<u16>,
) -> Result<()> {
    // A bit survives a merge only when every incoming path has initialized that local.
    let mut initialized = vec![None; blocks.len()];
    initialized[0] = Some(initial_mask);
    let mut queue = vec![0];
    while let Some(index) = queue.pop() {
        let Some(mut state) = initialized[index] else {
            unreachable!()
        };
        if let Some(declared) = declaration(index) {
            if declared & !state != 0 {
                let offset = blocks[index].code[0].0;
                return Err(format!(
                    "bytecode @{offset}: StackMapTable declara un local sin inicializar"
                )
                .into());
            }
            state = declared;
        }
        for (offset, opcode) in blocks[index].code {
            let (slot, read) = match *opcode {
                Opcode::Aload(slot)
                | Opcode::Iload(slot)
                | Opcode::Fload(slot)
                | Opcode::Iinc(slot, _) => (slot, true),
                Opcode::Astore(slot) | Opcode::Istore(slot) | Opcode::Fstore(slot) => (slot, false),
                _ => continue,
            };
            if usize::from(slot) >= local_count {
                return Err(format!("bytecode @{offset}: local {slot} fuera del perfil").into());
            }
            let bit = 1 << slot;
            if read && state & bit == 0 {
                return Err(format!("bytecode @{offset}: local {slot} sin inicializar").into());
            }
            state |= bit;
        }
        for next in blocks[index].next.into_iter().flatten() {
            let next_state = initialized[next].map_or(state, |existing| existing & state);
            if initialized[next] != Some(next_state) {
                initialized[next] = Some(next_state);
                queue.push(next);
            }
        }
    }
    if initialized.iter().any(Option::is_none) {
        return Err("El método AOT contiene bloques inalcanzables".into());
    }
    Ok(())
}
