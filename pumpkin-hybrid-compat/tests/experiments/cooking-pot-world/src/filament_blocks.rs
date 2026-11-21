//! Registers Filament blocks and the vanilla states Polymer shows clients in their place.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use pumpkin_data::Block;
use pumpkin_data::block_registry::{
    BlockDrops, BlockRegistration, PlacementRule, PlacementSource, PropertyDefinition,
    PropertyKind, ShapeDefinition,
};
use pumpkin_data::client_items::ClientItem;
use pumpkin_data::item::Item;
use pumpkin_data::item_registry::ItemRegistration;
use pumpkin_hybrid_compat::{
    Result,
    worldgen::filament::{BlockModel, FilamentBlock},
};

/// `HORIZONTAL_FACING` values in vanilla order.
const FACINGS: [&str; 4] = ["north", "south", "west", "east"];

/// The generated states Polymer hands out for a model type, in Polymer's order.
fn usable_states(model_type: &str) -> Result<Vec<u16>> {
    // `DefaultModelData`: every note block and target state except the default ones. The
    // remaining sources of full blocks are only needed beyond these 1364 states.
    match model_type {
        "full_block" => Ok([&Block::NOTE_BLOCK, &Block::TARGET]
            .into_iter()
            .flat_map(|block| {
                let default = block.default_state.id;
                block
                    .states
                    .iter()
                    .map(|s| s.id)
                    .filter(move |&id| id != default)
            })
            .map(|id| id.as_u16())
            .collect()),
        other => Err(format!("tipo de modelo de Filament {other} fuera del contrato").into()),
    }
}

/// The state Filament shows for block states without a model: `test_block[mode=fail]`.
fn error_state() -> Result<u16> {
    let block = &Block::TEST_BLOCK;
    let fail = block
        .parse_property("mode", "fail")
        .map_err(|_| "test_block sin modo fail")?;
    Ok(block
        .apply_properties(block.default_state.id, &[fail])
        .as_u16())
}

/// Polymer's state requests, which Filament makes per block in resource order.
#[derive(Default)]
struct Allocator {
    free: HashMap<String, std::collections::VecDeque<u16>>,
    models: HashMap<(String, BlockModel), u16>,
}

impl Allocator {
    fn request(&mut self, model_type: &str, model: &BlockModel) -> Result<u16> {
        let key = (model_type.to_owned(), model.clone());
        if let Some(&state) = self.models.get(&key) {
            return Ok(state);
        }
        if !self.free.contains_key(model_type) {
            self.free
                .insert(model_type.to_owned(), usable_states(model_type)?.into());
        }
        let state = self
            .free
            .get_mut(model_type)
            .and_then(std::collections::VecDeque::pop_front)
            .ok_or_else(|| format!("tipo de modelo {model_type} agotado"))?;
        self.models.insert(key, state);
        Ok(state)
    }
}

fn base_block(id: &str) -> Result<&'static Block> {
    Block::from_name(id)
        .filter(|block| !block.is_dynamic())
        .ok_or_else(|| format!("block_base {id} no es un bloque vanilla").into())
}

fn registration(block: &FilamentBlock) -> Result<BlockRegistration> {
    let properties = &block.properties;
    let base = base_block(&properties.block_base)?;
    let (namespace, path) = block.id.split_once(':').expect("namespaced id");
    let hardness = properties.destroy_time.unwrap_or(0.0);
    Ok(BlockRegistration {
        key: block.id.clone(),
        properties: if block.horizontal_facing {
            vec![PropertyDefinition {
                name: "facing".into(),
                kind: PropertyKind::Enum(FACINGS.iter().map(|f| (*f).into()).collect()),
            }]
        } else {
            Vec::new()
        },
        default_state: Vec::new(),
        hardness,
        // Vanilla `Properties::explosionResistance` clamps negative values to zero.
        blast_resistance: properties.explosion_resistance.unwrap_or(hardness).max(0.0),
        requires_correct_tool: properties.requires_tool,
        sound_type: base
            .default_state
            .get_sound_type()
            .name
            .to_ascii_lowercase(),
        luminance: properties.light_emission.unwrap_or(0).min(15),
        can_occlude: !properties.transparent,
        replaceable: properties.replaceable,
        map_color: base.map_color,
        collision_shape: if properties.collision {
            ShapeDefinition::FullCube
        } else {
            ShapeDefinition::Empty
        },
        selection_shape: ShapeDefinition::FullCube,
        connect_rules: Vec::new(),
        drops: BlockDrops::LootTable(
            properties
                .loot_table
                .clone()
                .unwrap_or_else(|| format!("{namespace}:blocks/{path}")),
        ),
        tags: block.block_tags.clone(),
    })
}

/// The registered state of `key`: `default`, or `property=value` pairs.
fn state_of(block: &'static Block, definition: &FilamentBlock, key: &str) -> Result<u16> {
    if key == "default" {
        return Ok(block.default_state.id.as_u16());
    }
    let mut facing = None;
    for pair in key.split(',') {
        match pair.split_once('=') {
            Some(("facing", value)) if definition.horizontal_facing => {
                facing = FACINGS.iter().position(|f| *f == value);
            }
            _ => facing = None,
        }
        if facing.is_none() {
            return Err(format!("estado {key} desconocido en {}", definition.id).into());
        }
    }
    let index = facing.ok_or_else(|| format!("estado {key} vacío en {}", definition.id))?;
    Ok(block.states[index].id.as_u16())
}

/// What clients see in place of the registered blocks and their items.
#[derive(Default)]
pub(super) struct ClientView {
    /// Registered state and the generated state clients receive.
    pub states: Vec<(u16, u16)>,
    /// Registered item and how clients see it.
    pub items: Vec<(u16, ClientItem)>,
}

/// Vanilla `Util::makeDescriptionId` for an item.
fn item_name(id: &str) -> String {
    let (namespace, path) = id.split_once(':').expect("namespaced id");
    format!("item.{namespace}.{}", path.replace('/', "."))
}

/// Registers the blocks and their items.
pub(super) fn register(
    jars: Vec<(PathBuf, BTreeMap<String, FilamentBlock>)>,
) -> Result<ClientView> {
    let mut definitions: BTreeMap<String, (PathBuf, FilamentBlock)> = BTreeMap::new();
    for (jar, blocks) in jars {
        for (path, block) in blocks {
            if let Some((previous, _)) = definitions.get(&path) {
                return Err(format!(
                    "{}: {path} ya se declara en {}",
                    jar.display(),
                    previous.display()
                )
                .into());
            }
            definitions.insert(path, (jar.clone(), block));
        }
    }
    let error = error_state()?;
    let mut allocator = Allocator::default();
    let mut view = ClientView::default();
    for (path, (jar, definition)) in &definitions {
        let fail =
            |error: Box<dyn std::error::Error>| format!("{}: {path}: {error}", jar.display());
        let block = Block::register_dynamic(registration(definition).map_err(fail)?)
            .map_err(|e| fail(e.to_string().into()))?;
        if let Some(flammable) = definition.flammable {
            Block::set_dynamic_flammable(&definition.id, flammable.spread, flammable.burn)
                .map_err(|e| fail(e.to_string().into()))?;
        }
        if definition.horizontal_facing {
            Block::set_dynamic_placement_rules(
                &definition.id,
                vec![PlacementRule {
                    property: "facing".into(),
                    source: PlacementSource::HorizontalFacing,
                    opposite: true,
                }],
            )
            .map_err(|e| fail(e.to_string().into()))?;
        }
        // `SimpleBlockItem`: Filament shows it as paper with the item's own model and name.
        let item = Item::register_dynamic(ItemRegistration {
            key: definition.id.clone(),
            components: Vec::new(),
            max_stack_size: Some(definition.properties.stack_size),
        })
        .map_err(|e| fail(format!("{e:?}").into()))?;
        Block::link_dynamic_item(&definition.id, item.id)
            .map_err(|e| fail(e.to_string().into()))?;
        view.items.push((
            item.id,
            ClientItem {
                item: &Item::PAPER,
                model: definition.id.clone(),
                name: item_name(&definition.id),
            },
        ));
        let mut shown = HashMap::new();
        for (key, model) in definition.request_order() {
            let state = state_of(block, definition, key).map_err(fail)?;
            if let Some(model_type) = definition.model_type(key) {
                let client = allocator.request(&model_type, model).map_err(fail)?;
                shown.insert(state, client);
            }
        }
        for state in block.states {
            let state = state.id.as_u16();
            view.states
                .push((state, shown.get(&state).copied().unwrap_or(error)));
        }
    }
    if !definitions.is_empty() {
        println!("Bloques Filament: {}", definitions.len());
    }
    Ok(view)
}
