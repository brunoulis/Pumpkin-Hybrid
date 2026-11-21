//! Builds Java resource-pack assets for Filament's entity blueprints and declared items.

use super::filament_animation::{AnimationClip, ClipSource, PartPose};
use super::{filament_entity::FilamentModel, read_resource_with_limit, tags::valid_resource_id};
use crate::{Result, jar_reader::JarReader};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::Path,
    sync::Arc,
};
use zip::{CompressionMethod::Deflated, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MAX_BLUEPRINT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ITEM_ASSET_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Deserialize)]
struct ItemModelAsset {
    parent: Option<String>,
    #[serde(default)]
    textures: BTreeMap<String, String>,
}

#[derive(Default)]
pub struct FilamentResourcePack {
    assets: BTreeMap<String, Vec<u8>>,
    models: BTreeMap<String, Arc<BlueprintModel>>,
}

impl FilamentResourcePack {
    /// Includes the resource definitions and clips referenced by inline biome sound events.
    pub fn add_sounds(
        &mut self,
        events: &BTreeSet<String>,
        jars: &[std::path::PathBuf],
    ) -> Result<()> {
        if !events.is_empty() {
            for (path, bytes) in super::sound_assets::load(events, jars)? {
                self.add_item_asset(path, bytes)?;
            }
        }
        Ok(())
    }

    /// Includes the armor layers shipped beside a trim pattern, when the JAR supplies them.
    pub fn add_trim_textures(&mut self, asset_id: &str, jar: &Path) -> Result<()> {
        let (namespace, path) = item_asset_id(asset_id)?;
        let mut archive = ZipArchive::new(JarReader::open(jar)?)?;
        for layer in ["humanoid", "humanoid_leggings"] {
            let texture = format!("assets/{namespace}/textures/trims/entity/{layer}/{path}.png");
            if archive.index_for_name(&texture).is_none() {
                continue;
            }
            let metadata = format!("{texture}.mcmeta");
            let bytes = read_resource_with_limit(&mut archive, &texture, MAX_ITEM_ASSET_BYTES)?;
            self.add_item_asset(texture, bytes)?;
            if archive.index_for_name(&metadata).is_some() {
                let bytes =
                    read_resource_with_limit(&mut archive, &metadata, MAX_ITEM_ASSET_BYTES)?;
                self.add_item_asset(metadata, bytes)?;
            }
        }
        Ok(())
    }

    /// Builds the modern item selector and includes the JAR's referenced model and textures.
    pub fn add_declared_item(&mut self, id: &str, model: &str, jar: &Path) -> Result<()> {
        let (namespace, path) = item_asset_id(id)?;
        let mut archive = ZipArchive::new(JarReader::open(jar)?)?;
        let mut pending = vec![model.to_owned()];
        let mut visited = BTreeSet::new();
        while let Some(reference) = pending.pop() {
            let (model_namespace, model_path) = item_asset_id(&reference)?;
            let name = format!("assets/{model_namespace}/models/{model_path}.json");
            if model_namespace == "minecraft" {
                continue;
            }
            if !visited.insert(name.clone()) {
                return Err(format!("{id}: referencia circular al modelo {reference}").into());
            }
            if visited.len() > 64 {
                return Err(format!("{id}: demasiados modelos enlazados").into());
            }
            let bytes = read_resource_with_limit(&mut archive, &name, MAX_ITEM_ASSET_BYTES)?;
            let fields: serde_json::Map<String, serde_json::Value> =
                serde_json::from_slice(&bytes)?;
            let definition: ItemModelAsset =
                serde_json::from_value(serde_json::Value::Object(fields))?;
            if let Some(parent) = definition.parent {
                pending.push(parent);
            }
            for reference in definition.textures.values() {
                if reference.starts_with('#') {
                    continue;
                }
                let (texture_namespace, texture_path) = item_asset_id(reference)?;
                if texture_namespace != "minecraft" {
                    let texture = format!("assets/{texture_namespace}/textures/{texture_path}.png");
                    let metadata = format!("{texture}.mcmeta");
                    let bytes =
                        read_resource_with_limit(&mut archive, &texture, MAX_ITEM_ASSET_BYTES)?;
                    self.add_item_asset(texture, bytes)?;
                    if archive.index_for_name(&metadata).is_some() {
                        let bytes = read_resource_with_limit(
                            &mut archive,
                            &metadata,
                            MAX_ITEM_ASSET_BYTES,
                        )?;
                        self.add_item_asset(metadata, bytes)?;
                    }
                }
            }
            self.add_item_asset(name, bytes)?;
        }
        let model = if model.contains(':') {
            model.to_owned()
        } else {
            format!("minecraft:{model}")
        };
        self.add_item_asset(
            format!("assets/{namespace}/items/{path}.json"),
            serde_json::to_vec(&json!({"model": {"type": "minecraft:model", "model": model}}))?,
        )
    }

    pub fn add_item_languages(&mut self, namespace: &str, jar: &Path) -> Result<()> {
        if !safe_path(namespace) {
            return Err(format!("namespace de traducciones inválido {namespace:?}").into());
        }
        let mut archive = ZipArchive::new(JarReader::open(jar)?)?;
        let prefix = format!("assets/{namespace}/lang/");
        let files: Vec<_> = archive
            .file_names()
            .filter(|name| {
                name.strip_prefix(&prefix)
                    .and_then(|path| path.strip_suffix(".json"))
                    .is_some_and(|locale| !locale.contains('/') && safe_path(locale))
            })
            .map(str::to_owned)
            .collect();
        for name in files {
            let bytes = read_resource_with_limit(&mut archive, &name, MAX_ITEM_ASSET_BYTES)?;
            let mut translations: BTreeMap<String, String> = serde_json::from_slice(&bytes)?;
            if let Some(previous) = self.assets.get(&name) {
                for (key, text) in serde_json::from_slice::<BTreeMap<String, String>>(previous)? {
                    if translations.get(&key).is_some_and(|value| value != &text) {
                        return Err(format!("traducción en conflicto en {name}: {key}").into());
                    }
                    translations.insert(key, text);
                }
            }
            self.assets.insert(name, serde_json::to_vec(&translations)?);
        }
        Ok(())
    }

    fn add_item_asset(&mut self, path: String, bytes: Vec<u8>) -> Result<()> {
        use std::collections::btree_map::Entry;
        match self.assets.entry(path) {
            Entry::Vacant(entry) => {
                entry.insert(bytes);
            }
            Entry::Occupied(entry) if entry.get() != &bytes => {
                return Err(format!("recurso de Filament en conflicto {}", entry.key()).into());
            }
            Entry::Occupied(_) => {}
        }
        Ok(())
    }

    /// Bakes a referenced Animated Java blueprint once per pack.
    pub fn add(
        &mut self,
        id: &str,
        jar: &Path,
        resource: &FilamentModel,
    ) -> Result<Arc<BlueprintModel>> {
        if let Some(parts) = self.models.get(id) {
            return Ok(parts.clone());
        }
        let (_, path) = id.split_once(':').ok_or("modelo sin namespace")?;
        if !safe_path(path) {
            return Err(format!("ruta de modelo de Filament inválida {path:?}").into());
        }
        let mut archive = ZipArchive::new(JarReader::open(jar)?)?;
        let bytes = read_resource_with_limit(&mut archive, &resource.entry, MAX_BLUEPRINT_BYTES)?;
        let blueprint: Blueprint = serde_json::from_slice(&bytes)?;
        let (assets, model) = blueprint.bake(path)?;
        if let Some((name, _)) = assets.iter().find(|(name, bytes)| {
            self.assets
                .get(*name)
                .is_some_and(|previous| previous != *bytes)
        }) {
            return Err(format!("recurso de Filament en conflicto {name}").into());
        }
        self.assets.extend(assets);
        let parts = Arc::new(model);
        self.models.insert(id.to_owned(), parts.clone());
        Ok(parts)
    }

    /// Writes a deterministic Java 26.3 resource pack next to the instance config.
    pub fn write(self, path: &Path) -> Result<bool> {
        if self.assets.is_empty() {
            return Ok(false);
        }
        let directory = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        {
            let mut zip = ZipWriter::new(file.as_file_mut());
            let options = SimpleFileOptions::default().compression_method(Deflated);
            zip.start_file("pack.mcmeta", options)?;
            zip.write_all(&serde_json::to_vec(&json!({
                "pack": {"description": "Pumpkin Hybrid Filament", "min_format": [97, 1], "max_format": 97}
            }))?)?;
            for (name, bytes) in self.assets {
                zip.start_file(name, options)?;
                zip.write_all(&bytes)?;
            }
            zip.finish()?;
        }
        file.persist(path)?;
        Ok(true)
    }
}

fn item_asset_id(id: &str) -> Result<(&str, &str)> {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    if !valid_resource_id(id) || !safe_path(namespace) || !safe_path(path) {
        return Err(format!("ID de recurso de ítem inválido {id:?}").into());
    }
    Ok((namespace, path))
}

/// Item model and the assembled rest pose in Filament's model space.
pub struct BlueprintPart {
    pub item_model: String,
    pub pose: PartPose,
}

pub struct BlueprintModel {
    pub parts: Vec<BlueprintPart>,
    nodes: Vec<BlueprintNode>,
    clips: Vec<serde_json::Value>,
}

impl BlueprintModel {
    pub fn compile_clip(&self, name: &str) -> Result<AnimationClip> {
        let source = self
            .clips
            .iter()
            .find(|clip| clip.get("name").and_then(serde_json::Value::as_str) == Some(name))
            .ok_or_else(|| format!("animación {name} ausente del blueprint"))?;
        let clip: ClipSource = serde_json::from_value(source.clone())?;
        clip.bake(&self.nodes, self.parts.len())
            .map_err(|error| format!("animación {name}: {error}").into())
    }
}

pub(super) struct BlueprintNode {
    pub id: String,
    pub parent: Option<usize>,
    pub offset: [f32; 3],
    pub rotation: [f32; 3],
    pub part_scale: Option<f32>,
}

#[derive(Clone, Copy)]
pub(super) struct RestPose {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: f32,
}

impl RestPose {
    // BIL faces the root along the opposite model axis.
    pub(super) const ROOT: Self = Self {
        translation: [0.0; 3],
        rotation: [0.0, 1.0, 0.0, 0.0],
        scale: 1.0,
    };

    pub(super) fn child(self, offset: [f32; 3], euler: [f32; 3]) -> Self {
        let [(sx, cx), (sy, cy), (sz, cz)] =
            euler.map(|degrees| (degrees.to_radians() * 0.5).sin_cos());
        // Blockbench applies Z, then Y, then X in its local transform.
        let local = [
            cz * cy * sx - sz * sy * cx,
            cz * sy * cx + sz * cy * sx,
            sz * cy * cx - cz * sy * sx,
            cz * cy * cx + sz * sy * sx,
        ];
        let [x, y, z, w] = self.rotation;
        let [i, j, k, r] = local;
        let rotated = rotate(self.rotation, offset.map(|value| value * self.scale));
        Self {
            translation: std::array::from_fn(|axis| self.translation[axis] + rotated[axis]),
            scale: self.scale,
            rotation: [
                w * i + x * r + y * k - z * j,
                w * j - x * k + y * r + z * i,
                w * k + x * j - y * i + z * r,
                w * r - x * i - y * j - z * k,
            ],
        }
    }
}

impl RestPose {
    pub(super) fn part(self, geometry_scale: f32) -> PartPose {
        PartPose {
            translation: self.translation,
            rotation: self.rotation,
            scale: self.scale * geometry_scale,
        }
    }
}

fn cross([a, b, c]: [f32; 3], [x, y, z]: [f32; 3]) -> [f32; 3] {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}

fn rotate([x, y, z, w]: [f32; 4], vector: [f32; 3]) -> [f32; 3] {
    let axis = [x, y, z];
    let twice_cross = cross(axis, vector).map(|value| 2.0 * value);
    let correction = cross(axis, twice_cross);
    std::array::from_fn(|i| vector[i] + w * twice_cross[i] + correction[i])
}

#[derive(Deserialize)]
struct Blueprint {
    meta: Meta,
    resolution: Resolution,
    textures: Vec<Texture>,
    elements: Vec<Cube>,
    groups: Vec<Group>,
    outliner: Vec<Child>,
    #[serde(default)]
    variants: VariantList,
    #[serde(default)]
    animations: Vec<serde_json::Value>,
}

#[derive(Default, Deserialize)]
struct VariantList {
    #[serde(default)]
    list: Vec<Variant>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Variant {
    name: String,
    #[serde(default, alias = "texture_map")]
    texture_map: BTreeMap<String, String>,
    #[serde(default)]
    affected_bones: Vec<AffectedBone>,
    #[serde(default)]
    affected_bones_is_a_whitelist: bool,
}

#[derive(Deserialize)]
struct AffectedBone {
    value: String,
}

struct BakedVariant<'a> {
    name: String,
    replacements: BTreeMap<String, String>,
    affected: BTreeSet<&'a str>,
    whitelist: bool,
}

impl<'a> BakedVariant<'a> {
    fn compile(
        variant: &'a Variant,
        textures: &BTreeMap<String, (String, String)>,
    ) -> Result<Self> {
        let name = variant.name.to_ascii_lowercase();
        if !safe_path(&name) || name.contains('/') {
            return Err(format!("nombre de variante inválido {name:?}").into());
        }
        let mut replacements = BTreeMap::new();
        for (from, to) in &variant.texture_map {
            let (slot, _) = textures
                .get(from)
                .ok_or_else(|| format!("textura de variante ausente {from}"))?;
            let (_, location) = textures
                .get(to)
                .ok_or_else(|| format!("textura de variante ausente {to}"))?;
            if replacements
                .insert(slot.clone(), location.clone())
                .is_some()
            {
                return Err(format!("textura de variante repetida {slot}").into());
            }
        }
        Ok(Self {
            name,
            replacements,
            affected: variant
                .affected_bones
                .iter()
                .map(|bone| bone.value.as_str())
                .collect(),
            whitelist: variant.affected_bones_is_a_whitelist,
        })
    }
}

#[derive(Deserialize)]
struct Meta {
    format: String,
    format_version: String,
}

#[derive(Deserialize)]
struct Resolution {
    width: u32,
    height: u32,
}

#[derive(Deserialize)]
struct Texture {
    uuid: String,
    id: TextureId,
    name: String,
    source: String,
    width: u32,
    height: u32,
    #[serde(default = "one")]
    frame_time: u32,
}

const fn one() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TextureId {
    String(String),
    Number(u32),
}

impl TextureId {
    fn as_key(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Self::String(key) => key.as_str().into(),
            Self::Number(key) => key.to_string().into(),
        }
    }
}

#[derive(Deserialize)]
struct Cube {
    uuid: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    from: [f32; 3],
    #[serde(default)]
    to: [f32; 3],
    #[serde(default)]
    origin: [f32; 3],
    #[serde(default)]
    rotation: [f32; 3],
    #[serde(default)]
    inflate: f32,
    #[serde(default)]
    shade: bool,
    #[serde(default)]
    light_emission: u8,
    #[serde(default)]
    faces: BTreeMap<String, Face>,
}

#[derive(Deserialize)]
struct Face {
    uv: [f32; 4],
    texture: Option<TextureId>,
    cullface: Option<String>,
    #[serde(default)]
    rotation: u16,
    #[serde(default)]
    tintindex: i32,
}

#[derive(Deserialize)]
struct Group {
    uuid: String,
    name: String,
    origin: [f32; 3],
    #[serde(default)]
    rotation: [f32; 3],
    #[serde(default)]
    export: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Child {
    Element(String),
    Bone(Bone),
}

#[derive(Deserialize)]
struct Bone {
    uuid: String,
    children: Vec<Child>,
}

fn safe_path(path: &str) -> bool {
    valid_resource_id(path)
        && !path.contains(':')
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn texture_name(name: &str) -> Result<String> {
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase();
    let name = name.trim_end_matches(".png");
    if !safe_path(name) {
        return Err(format!("nombre de textura de Filament inválido {name:?}").into());
    }
    Ok(name.to_owned())
}

impl Blueprint {
    fn bake(mut self, model: &str) -> Result<(BTreeMap<String, Vec<u8>>, BlueprintModel)> {
        let clips = std::mem::take(&mut self.animations);
        let version: Vec<_> = self
            .meta
            .format_version
            .split('.')
            .map(str::parse::<u32>)
            .collect::<std::result::Result<_, _>>()?;
        if self.meta.format != "animated-java:format/blueprint"
            || !matches!(version.as_slice(), [1, minor, patch] if *minor > 10 || *minor == 10 && *patch >= 1)
            || self.resolution.width == 0
            || self.resolution.height == 0
        {
            return Err(format!(
                "formato o resolución de blueprint fuera del contrato ({})",
                self.meta.format_version
            )
            .into());
        }

        let mut assets = BTreeMap::new();
        let mut textures = BTreeMap::new();
        for texture in &self.textures {
            let name = texture_name(&texture.name)?;
            let key = texture.id.as_key();
            if key.parse::<u32>().is_err() || texture.width == 0 || texture.height == 0 {
                return Err(format!("metadatos de textura inválidos {name:?}").into());
            }
            let encoded = texture
                .source
                .strip_prefix("data:image/png;base64,")
                .ok_or_else(|| format!("se esperaba una textura PNG embebida {name:?}"))?;
            let png = BASE64_STANDARD.decode(encoded)?;
            if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err(format!("textura PNG inválida {name:?}").into());
            }
            let path = format!("assets/bil/textures/item/{model}/{name}.png");
            insert_asset(&mut assets, path.clone(), png)?;
            if texture.height.is_multiple_of(texture.width) {
                insert_asset(
                    &mut assets,
                    format!("{path}.mcmeta"),
                    serde_json::to_vec(&json!({"animation": {"frametime": texture.frame_time}}))?,
                )?;
            }
            let location = format!("bil:item/{model}/{name}");
            for source in [texture.uuid.as_str(), key.as_ref()] {
                if textures
                    .insert(source.to_owned(), (key.to_string(), location.clone()))
                    .is_some()
                {
                    return Err(format!("identificador de textura duplicado {source}").into());
                }
            }
        }

        let mut groups = BTreeMap::new();
        for group in &self.groups {
            if !safe_path(&group.uuid)
                || group.uuid.contains('/')
                || groups.insert(group.uuid.as_str(), group).is_some()
            {
                return Err(format!("ID de grupo inválido o duplicado {}", group.uuid).into());
            }
        }
        let mut cubes = BTreeMap::new();
        for element in &self.elements {
            if cubes.insert(element.uuid.as_str(), element).is_some() {
                return Err(format!("elemento duplicado {}", element.uuid).into());
            }
        }
        let variants = self
            .variants
            .list
            .iter()
            .map(|variant| BakedVariant::compile(variant, &textures))
            .collect::<Result<_>>()?;
        let mut visit = Bake {
            resolution: [self.resolution.width as f32, self.resolution.height as f32],
            model,
            textures,
            variants,
            groups,
            cubes,
            visited_groups: BTreeSet::new(),
            visited_elements: BTreeSet::new(),
            assets,
            parts: Vec::new(),
            nodes: Vec::new(),
        };
        visit.visit(&self.outliner, [0.0; 3], RestPose::ROOT, None)?;
        Ok((
            visit.assets,
            BlueprintModel {
                parts: visit.parts,
                nodes: visit.nodes,
                clips,
            },
        ))
    }
}

fn insert_asset(
    assets: &mut BTreeMap<String, Vec<u8>>,
    path: String,
    bytes: Vec<u8>,
) -> Result<()> {
    if assets.insert(path.clone(), bytes).is_some() {
        return Err(format!("recurso duplicado {path}").into());
    }
    Ok(())
}

struct Bake<'a> {
    resolution: [f32; 2],
    model: &'a str,
    textures: BTreeMap<String, (String, String)>,
    variants: Vec<BakedVariant<'a>>,
    groups: BTreeMap<&'a str, &'a Group>,
    cubes: BTreeMap<&'a str, &'a Cube>,
    visited_groups: BTreeSet<&'a str>,
    visited_elements: BTreeSet<&'a str>,
    assets: BTreeMap<String, Vec<u8>>,
    parts: Vec<BlueprintPart>,
    nodes: Vec<BlueprintNode>,
}

impl<'a> Bake<'a> {
    fn visit(
        &mut self,
        nodes: &'a [Child],
        origin: [f32; 3],
        parent: RestPose,
        parent_index: Option<usize>,
    ) -> Result<()> {
        for entry in nodes {
            let Child::Bone(node) = entry else {
                continue;
            };
            let group = self
                .groups
                .get(node.uuid.as_str())
                .copied()
                .ok_or_else(|| format!("grupo ausente {}", node.uuid))?;
            if !self.visited_groups.insert(&node.uuid) {
                return Err(format!("grupo repetido {}", node.uuid).into());
            }
            let offset = std::array::from_fn(|axis| (group.origin[axis] - origin[axis]) / 16.0);
            let rest = parent.child(offset, group.rotation);
            let before = self.parts.len();
            if group.export && group.name != "hitbox" {
                self.bake_bone(node, group.origin, rest)?;
            }
            let part_scale = self.parts.get(before).map(|part| part.pose.scale);
            let index = self.nodes.len();
            self.nodes.push(BlueprintNode {
                id: node.uuid.clone(),
                parent: parent_index,
                offset,
                rotation: group.rotation,
                part_scale,
            });
            self.visit(&node.children, group.origin, rest, Some(index))?;
        }
        Ok(())
    }

    fn bake_bone(&mut self, node: &'a Bone, origin: [f32; 3], rest: RestPose) -> Result<()> {
        let mut cubes = Vec::new();
        let mut low = [0.0f32; 3];
        let mut high = [0.0f32; 3];
        for child in &node.children {
            let Child::Element(id) = child else {
                continue;
            };
            let cube = self
                .cubes
                .get(id.as_str())
                .ok_or_else(|| format!("elemento ausente {id}"))?;
            if !self.visited_elements.insert(id) {
                return Err(format!("elemento repetido {id}").into());
            }
            if cube.kind != "cube" {
                continue;
            }
            let from = std::array::from_fn(|axis| cube.from[axis] - cube.inflate - origin[axis]);
            let to = std::array::from_fn(|axis| cube.to[axis] + cube.inflate - origin[axis]);
            for axis in 0..3 {
                low[axis] = low[axis].min(from[axis]);
                high[axis] = high[axis].max(to[axis]);
            }
            cubes.push((cube, from, to));
        }
        if cubes.is_empty() {
            return Ok(());
        }

        let span = (0..3)
            .map(|axis| high[axis] - low[axis])
            .fold(0.0f32, f32::max);
        let scale = (24.0 / span).min(1.0);
        let mut textures = BTreeMap::new();
        let mut elements = Vec::new();
        for (cube, from, to) in cubes {
            let mut faces = BTreeMap::new();
            for (direction, face) in &cube.faces {
                let Some(texture) = &face.texture else {
                    continue;
                };
                let texture = texture.as_key();
                let (key, location) = self
                    .textures
                    .get(texture.as_ref())
                    .ok_or_else(|| format!("textura ausente {texture} en {}", cube.uuid))?;
                textures.insert(key.as_str(), location.as_str());
                let uv = std::array::from_fn::<_, 4, _>(|axis| {
                    face.uv[axis] * 16.0 / self.resolution[axis % 2]
                });
                let mut json =
                    json!({"texture": format!("#{key}"), "uv": uv, "tintindex": face.tintindex});
                if face.rotation != 0 {
                    json["rotation"] = json!(face.rotation);
                }
                if let Some(cull) = &face.cullface {
                    json["cullface"] = json!(cull);
                }
                faces.insert(direction, json);
            }
            let coordinates = |local: [f32; 3]| local.map(|value| value * scale + 8.0);
            let [x, y, z] = cube.rotation;
            let local_origin = std::array::from_fn(|axis| cube.origin[axis] - origin[axis]);
            let mut json = json!({
                "from": coordinates(from), "to": coordinates(to), "faces": faces,
                "rotation": {"x": x, "y": y, "z": z, "origin": coordinates(local_origin)}
            });
            if cube.shade {
                json["shade"] = json!(true);
            }
            if cube.light_emission > 0 {
                json["light_emission"] = json!(cube.light_emission);
            }
            elements.push(json);
        }
        let part = format!("{}_{}", self.model, node.uuid);
        self.parts.push(BlueprintPart {
            item_model: format!("bil:{}_{part}", self.model),
            pose: rest.part(scale.recip()),
        });
        write_part(
            &mut self.assets,
            self.model,
            &part,
            &elements,
            textures.clone(),
        )?;
        for variant in &self.variants {
            if variant.affected.contains(node.uuid.as_str()) != variant.whitelist {
                continue;
            }
            let mapped = textures
                .iter()
                .map(|(&slot, &base)| {
                    (
                        slot,
                        variant.replacements.get(slot).map_or(base, String::as_str),
                    )
                })
                .collect();
            let part = format!("{part}_{}", variant.name);
            write_part(&mut self.assets, self.model, &part, &elements, mapped)?;
        }
        Ok(())
    }
}

fn write_part(
    assets: &mut BTreeMap<String, Vec<u8>>,
    model: &str,
    part: &str,
    elements: &[serde_json::Value],
    mut textures: BTreeMap<&str, &str>,
) -> Result<()> {
    if let Some((_, particle)) = textures.first_key_value() {
        textures.insert("particle", *particle);
    }
    let location = format!("bil:item/{model}/{part}");
    insert_asset(
        assets,
        format!("assets/bil/models/item/{model}/{part}.json"),
        serde_json::to_vec(&json!({
            "textures": textures, "elements": elements,
            "display": {"head": {"rotation": [0, 180, 0]}}
        }))?,
    )?;
    insert_asset(
        assets,
        format!("assets/bil/items/{model}_{part}.json"),
        serde_json::to_vec(&json!({"model": {
            "type": "minecraft:model", "model": location,
            "tints": [{"type": "minecraft:dye", "default": 16777215}]
        }}))?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::RestPose;

    #[test]
    fn nested_group_origin_follows_the_parent_rotation() {
        let parent = RestPose::ROOT.child([1.0, 0.0, 0.0], [0.0, 0.0, 90.0]);
        let child = parent.child([1.0, 0.0, 0.0], [0.0; 3]);
        for (position, expected) in child.translation.into_iter().zip([-1.0, 1.0, 0.0]) {
            assert!((position - expected).abs() < 1e-6);
        }
    }
}
