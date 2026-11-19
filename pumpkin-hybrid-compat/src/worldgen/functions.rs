use std::collections::{BTreeMap, HashMap, HashSet};

use super::TagDefinition;
use crate::Result;

#[derive(Default)]
pub struct FunctionPack {
    pub bodies: BTreeMap<String, Vec<String>>,
    pub tags: Vec<TagDefinition>,
}

impl FunctionPack {
    pub fn extend(&mut self, other: Self) -> Result<()> {
        if let Some(doubled) = other.bodies.keys().find(|id| self.bodies.contains_key(*id)) {
            return Err(format!("function {doubled} se repite entre JARs").into());
        }
        self.bodies.extend(other.bodies);
        self.tags.extend(other.tags);
        Ok(())
    }

    pub fn resolve_tags(&self) -> Result<HashMap<String, Vec<String>>> {
        let mut definitions: BTreeMap<&str, Vec<_>> = BTreeMap::new();
        for tag in &self.tags {
            definitions
                .entry(&tag.name)
                .or_default()
                .extend(&tag.values);
        }
        let mut resolved = HashMap::new();
        for &tag in definitions.keys() {
            self.resolve_tag(tag, &definitions, &mut Vec::new(), &mut resolved)?;
        }
        Ok(resolved)
    }

    fn resolve_tag<'a>(
        &self,
        tag: &'a str,
        definitions: &BTreeMap<&'a str, Vec<&super::TagEntry>>,
        stack: &mut Vec<&'a str>,
        resolved: &mut HashMap<String, Vec<String>>,
    ) -> Result<()> {
        if resolved.contains_key(tag) {
            return Ok(());
        }
        if stack.len() == 64 || stack.contains(&tag) {
            return Err(
                format!("etiqueta de funciones #{tag}: ciclo o demasiadas referencias").into(),
            );
        }
        stack.push(tag);
        let mut functions = Vec::new();
        let mut seen = HashSet::new();
        for entry in &definitions[tag] {
            let (id, required) = entry.parts();
            let target_tag = id.strip_prefix('#');
            let name = target_tag.unwrap_or(id);
            let qualified;
            let name = if name.contains(':') {
                name
            } else {
                qualified = format!("minecraft:{name}");
                &qualified
            };
            if target_tag.is_some() {
                if let Some((&target, _)) = definitions.get_key_value(name) {
                    self.resolve_tag(target, definitions, stack, resolved)?;
                    for function in &resolved[target] {
                        if seen.insert(function.clone()) {
                            functions.push(function.clone());
                        }
                    }
                    continue;
                }
            } else if let Some((function, _)) = self.bodies.get_key_value(name) {
                if seen.insert(function.clone()) {
                    functions.push(function.clone());
                }
                continue;
            }
            if required {
                return Err(format!("etiqueta de funciones #{tag} requiere {id}").into());
            }
        }
        stack.pop();
        resolved.insert(tag.to_owned(), functions);
        Ok(())
    }
}

pub(super) fn parse_function(path: &str, content: &[u8]) -> Result<Vec<String>> {
    let text = std::str::from_utf8(content).map_err(|error| format!("{path}: {error}"))?;
    let mut lines = text.lines().enumerate();
    let mut commands = Vec::new();
    while let Some((index, line)) = lines.next() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix('/').unwrap_or(line);
        let mut command = line.to_owned();
        while command.ends_with('\\') {
            command.pop();
            let (_, continuation) = lines.next().ok_or_else(|| {
                format!("{path}:{}: continuación de comando incompleta", index + 1)
            })?;
            command.push_str(continuation.trim());
        }
        if let Some(mut template) = command.strip_prefix('$') {
            let error = || format!("{path}:{}: macro de función inválida", index + 1);
            if !template.contains("$(") {
                return Err(error().into());
            }
            while let Some((_, tail)) = template.split_once("$(") {
                let (name, remaining) = tail.split_once(')').ok_or_else(error)?;
                if !name.chars().all(|c| c == '_' || c.is_alphanumeric()) {
                    return Err(error().into());
                }
                template = remaining;
            }
        }
        commands.push(command);
    }
    Ok(commands)
}
