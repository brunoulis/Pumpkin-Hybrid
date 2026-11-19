use super::{bytecode, digest};
use crate::{Result, jar_reader::JarReader};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

const SERIALIZER: &str =
    "vectorwing/farmersdelight/common/crafting/CookingPotRecipe$Serializer.class";
const SERIALIZER_HASH: &str = "8c09beaf22e74e78d9b68464c50b34a6ade3ade22348161209c3c8cb74be077e";
const RECIPE_ROOT: &str = "data/farmersdelight/recipe/";
const MAX_INPUTS: usize = 6;

pub struct CookingRecipes(BTreeMap<String, CookingRecipe>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CookingStack {
    pub id: String,
    #[serde(default = "one")]
    pub count: u8,
}

#[derive(Deserialize)]
pub struct CookingRecipe {
    #[serde(rename = "type")]
    recipe_type: String,
    #[serde(rename = "cookingtime", default = "default_duration")]
    pub duration: i32,
    #[serde(default)]
    pub experience: f32,
    ingredients: Vec<Ingredient>,
    pub result: CookingStack,
    pub container: Option<CookingStack>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Ingredient {
    Id(String),
    Alternatives(Vec<Ingredient>),
    FabricAny(FabricAny),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FabricAny {
    #[serde(rename = "fabric:type")]
    kind: String,
    ingredients: Vec<Ingredient>,
}

const fn one() -> u8 {
    1
}

const fn default_duration() -> i32 {
    // The pinned serializer defaults an omitted cookingtime to 200.
    200
}

impl CookingRecipes {
    pub fn load(jar: &Path) -> Result<Self> {
        let mut archive = zip::ZipArchive::new(JarReader::open(jar)?)?;
        let serializer = bytecode::read_entry(&mut archive, SERIALIZER, 64 * 1024)?;
        if digest(serializer.as_slice())? != SERIALIZER_HASH {
            return Err(format!("{SERIALIZER}: serializador de recetas fuera del perfil").into());
        }
        let entries = archive
            .file_names()
            .filter(|path| {
                path.starts_with("data/farmersdelight/recipe/cooking/") && path.ends_with(".json")
            })
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut recipes = BTreeMap::new();
        for path in entries {
            let json = bytecode::read_entry(&mut archive, &path, 64 * 1024)?;
            let recipe: CookingRecipe =
                serde_json::from_slice(&json).map_err(|error| format!("{path}: {error}"))?;
            if recipe.recipe_type != "farmersdelight:cooking"
                || !(1..=MAX_INPUTS).contains(&recipe.ingredients.len())
                || !recipe.ingredients.iter().all(Ingredient::supported)
                || !recipe.experience.is_finite()
                || recipe.experience < 0.0
                || !recipe.result.valid()
                || recipe
                    .container
                    .as_ref()
                    .is_some_and(|stack| !stack.valid())
            {
                return Err(format!("{path}: receta de olla fuera del perfil").into());
            }
            let key = path
                .strip_prefix(RECIPE_ROOT)
                .and_then(|path| path.strip_suffix(".json"))
                .ok_or_else(|| format!("{path}: ruta de receta incompatible"))?;
            recipes.insert(format!("farmersdelight:{key}"), recipe);
        }
        if recipes.is_empty() {
            return Err("El JAR carece de recetas de olla".into());
        }
        Ok(Self(recipes))
    }

    pub fn get(&self, id: &str) -> Option<&CookingRecipe> {
        self.0.get(id)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn has_ingredient(
        &self,
        item: &str,
        in_tag: impl Fn(&str, &str) -> bool,
        available: impl Fn(&CookingRecipe) -> bool,
    ) -> bool {
        self.0.values().any(|recipe| {
            available(recipe)
                && recipe
                    .ingredients
                    .iter()
                    .any(|ingredient| ingredient.matches(item, &in_tag))
        })
    }

    /// Read the membership contributed by this JAR for a single item tag.
    pub fn jar_tag(jar: &Path, id: &str) -> Result<Vec<String>> {
        if !valid_id(id) {
            return Err(format!("Etiqueta de ítems inválida: {id}").into());
        }
        let (namespace, path) = id.split_once(':').ok_or("Etiqueta sin namespace")?;
        let entry = format!("data/{namespace}/tags/item/{path}.json");
        let mut archive = zip::ZipArchive::new(JarReader::open(jar)?)?;
        let json = bytecode::read_entry(&mut archive, &entry, 64 * 1024)?;
        #[derive(Deserialize)]
        struct ItemTag {
            values: Vec<String>,
        }
        let tag: ItemTag =
            serde_json::from_slice(&json).map_err(|error| format!("{entry}: {error}"))?;
        if !tag.values.iter().all(|value| valid_id(value)) {
            return Err(
                format!("{entry}: se esperaba una etiqueta plana de identificadores").into(),
            );
        }
        Ok(tag.values)
    }
    pub(super) fn matching<'a>(
        &'a self,
        inputs: &[&str],
        in_tag: &impl Fn(&str, &str) -> bool,
    ) -> Result<Option<(&'a str, &'a CookingRecipe)>> {
        let mut candidates = self
            .0
            .iter()
            .filter(|(_, recipe)| recipe.matches(inputs, in_tag));
        let first = candidates.next();
        if let (Some((id, _)), Some((other, _))) = (first, candidates.next()) {
            return Err(format!("Olla: coinciden varias recetas ({id}, {other})").into());
        }
        Ok(first.map(|(id, recipe)| (id.as_str(), recipe)))
    }
}

impl CookingStack {
    fn valid(&self) -> bool {
        valid_id(&self.id) && (1..=99).contains(&self.count)
    }
}

impl CookingRecipe {
    /// Each occupied input slot contributes one ingredient, regardless of stack size.
    pub fn matches(&self, inputs: &[&str], in_tag: impl Fn(&str, &str) -> bool) -> bool {
        if inputs.len() != self.ingredients.len() {
            return false;
        }
        let mut reachable = 1_u64;
        for ingredient in &self.ingredients {
            let mut mask = 0_usize;
            for (slot, item) in inputs.iter().enumerate() {
                if ingredient.matches(item, &in_tag) {
                    mask |= 1 << slot;
                }
            }
            let mut next = 0_u64;
            while reachable != 0 {
                let used = reachable.trailing_zeros() as usize;
                reachable &= reachable - 1;
                let mut free = mask & !used;
                while free != 0 {
                    let slot = 1 << free.trailing_zeros();
                    next |= 1 << (used | slot);
                    free &= free - 1;
                }
            }
            reachable = next;
        }
        reachable != 0
    }
}

impl Ingredient {
    fn supported(&self) -> bool {
        match self {
            Self::Id(id) => valid_id(id.strip_prefix('#').unwrap_or(id)),
            Self::Alternatives(children) => {
                !children.is_empty() && children.iter().all(Self::supported)
            }
            Self::FabricAny(any) => {
                any.kind == "fabric:any"
                    && !any.ingredients.is_empty()
                    && any.ingredients.iter().all(Self::supported)
            }
        }
    }

    fn matches(&self, item: &str, in_tag: &impl Fn(&str, &str) -> bool) -> bool {
        match self {
            Self::Id(id) => id
                .strip_prefix('#')
                .map_or_else(|| id == item, |tag| in_tag(tag, item)),
            Self::Alternatives(children) => {
                children.iter().any(|child| child.matches(item, in_tag))
            }
            Self::FabricAny(any) => any
                .ingredients
                .iter()
                .any(|child| child.matches(item, in_tag)),
        }
    }
}

fn valid_id(id: &str) -> bool {
    let Some((namespace, path)) = id.split_once(':') else {
        return false;
    };
    let basic =
        |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte);
    !namespace.is_empty()
        && namespace.bytes().all(basic)
        && !path.is_empty()
        && path.bytes().all(|byte| basic(byte) || byte == b'/')
}
