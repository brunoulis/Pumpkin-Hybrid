use std::sync::Arc;

use pumpkin_data::{Mirror, Rotation};
use pumpkin_hybrid_compat::{
    Result,
    checksum::digest,
    worldgen::{TemplateEntry as Definition, TemplateRotation},
};
use pumpkin_world::generation::{
    feature::features::template::{TemplateBlocks, TemplateEntry},
    structure::template::{BlockStateResolver, StructureTemplate, get_template},
};

pub(super) fn compile(id: &str, bytes: Option<&[u8]>) -> Result<(String, Arc<TemplateBlocks>)> {
    let (fingerprint, template) = match bytes {
        Some(bytes) => (
            digest(bytes)?,
            Arc::new(StructureTemplate::from_nbt_bytes(bytes)?),
        ),
        None => (
            digest(id.as_bytes())?,
            get_template(id).ok_or("referencia de plantilla desconocida")?,
        ),
    };
    if template.palettes.len() != 1 || !template.entities.is_empty() {
        return Err("template requiere una paleta y ninguna entidad".into());
    }
    let size = template.size;
    let mut blocks = Vec::with_capacity(template.blocks.len());
    for block in &template.blocks {
        let pos = block.pos;
        let index = block.state as usize;
        if pos.x < 0
            || pos.x >= size.x
            || pos.y < 0
            || pos.y >= size.y
            || pos.z < 0
            || pos.z >= size.z
            || index >= template.palette.len()
        {
            return Err("template: posición o índice de paleta fuera de rango".into());
        }
        if block.nbt.is_some() {
            return Err("template: NBT de entidad de bloque fuera del contrato".into());
        }
        blocks.push((pos, index));
    }
    if blocks.is_empty() {
        return Err("template requiere al menos un bloque".into());
    }
    let palette = template
        .palette
        .iter()
        .map(|entry| {
            let [Some(none), Some(clockwise), Some(half), Some(counter)] =
                Rotation::values().map(|rot| BlockStateResolver::resolve(entry, rot, Mirror::None))
            else {
                return Err(
                    format!("template: estado de bloque desconocido {}", entry.name).into(),
                );
            };
            if none.block_entity_type != u16::MAX
                || none.is_waterlogged()
                || none.set_waterlogged(true).is_some()
            {
                return Err(format!(
                    "template: estado de bloque fuera del contrato {}",
                    entry.name
                )
                .into());
            }
            Ok([none, clockwise, half, counter])
        })
        .collect::<Result<_>>()?;
    Ok((
        fingerprint,
        Arc::new(TemplateBlocks {
            size,
            blocks,
            palette,
        }),
    ))
}

pub(super) fn entry(definition: &Definition, blocks: Arc<TemplateBlocks>) -> TemplateEntry {
    let rotations = definition.rotations.as_ref().map_or_else(
        || Rotation::values().to_vec(),
        |rotations| {
            rotations
                .iter()
                .map(|rotation| match rotation {
                    TemplateRotation::None => Rotation::None,
                    TemplateRotation::Clockwise90 => Rotation::Clockwise90,
                    TemplateRotation::HalfTurn => Rotation::Rotate180,
                    TemplateRotation::CounterClockwise90 => Rotation::CounterClockwise90,
                })
                .collect()
        },
    );
    TemplateEntry { blocks, rotations }
}
