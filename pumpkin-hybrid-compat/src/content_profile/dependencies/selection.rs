use super::{BUILT_INS, Mod, PROFILE, matches, version};
use pumpkin_hybrid_compat::Result;
use std::collections::BTreeMap;
use varisat::{ExtendFormula, Lit, Solver};

pub(super) fn select(mods: &[Mod]) -> Result<Vec<bool>> {
    const MAX_CANDIDATES: usize = 4096;
    if mods.len() > MAX_CANDIDATES {
        return Err(format!(
            "{PROFILE}: la selección de versiones supera {MAX_CANDIDATES} candidatos"
        )
        .into());
    }
    let (origins, candidate_for) = group_identical(mods);
    let candidates = origins
        .iter()
        .map(|group| &mods[group[0]])
        .collect::<Vec<_>>();
    let mut solver = Solver::new();
    let chosen = (0..candidates.len())
        .map(|_| solver.new_lit())
        .collect::<Vec<_>>();
    let built_ins = BUILT_INS.into_iter().collect::<BTreeMap<_, _>>();
    let mut providers = BTreeMap::<&str, Vec<usize>>::new();
    let mut roots = BTreeMap::<&str, &str>::new();
    for (index, module) in candidates.iter().enumerate() {
        let enabled = chosen[index];
        if module.embedded.is_some() {
            let mut clause = vec![!enabled];
            clause.extend(origins[index].iter().map(|&origin| {
                let parent = mods[origin].embedded.as_ref().unwrap().parent;
                chosen[candidate_for[parent]]
            }));
            solver.add_clause(&clause);
        } else {
            if let Some(source) = roots.insert(&module.id, &module.source) {
                return Err(format!(
                    "{PROFILE}: {}: proveedor Fabric duplicado para {} (también en {source})",
                    module.source, module.id
                )
                .into());
            }
            solver.add_clause(&[enabled]);
        }
        for id in std::iter::once(&module.id).chain(&module.provides) {
            let group = providers.entry(id).or_default();
            if group.last() != Some(&index) {
                group.push(index);
            }
        }
    }
    for (id, group) in &providers {
        if built_ins.contains_key(id) {
            for &index in group {
                solver.add_clause(&[!chosen[index]]);
            }
        } else {
            enforce_unique(&mut solver, group.iter().map(|index| chosen[*index]));
        }
    }
    for (index, module) in candidates.iter().enumerate() {
        let enabled = chosen[index];
        for (id, requirement) in &module.depends {
            if let Some(actual) = built_ins.get(id.as_str()) {
                if !matches(module, id, requirement, actual)? {
                    solver.add_clause(&[!enabled]);
                }
                continue;
            }
            let mut clause = vec![!enabled];
            for &candidate in providers.get(id.as_str()).into_iter().flatten() {
                if matches(module, id, requirement, &candidates[candidate].version)? {
                    clause.push(chosen[candidate]);
                }
            }
            solver.add_clause(&clause);
        }
        for (id, requirement) in &module.breaks {
            if let Some(actual) = built_ins.get(id.as_str()) {
                if matches(module, id, requirement, actual)? {
                    solver.add_clause(&[!enabled]);
                }
                continue;
            }
            for &candidate in providers.get(id.as_str()).into_iter().flatten() {
                if matches(module, id, requirement, &candidates[candidate].version)? {
                    solver.add_clause(&[!enabled, !chosen[candidate]]);
                }
            }
        }
    }

    if !solver.solve()? {
        let roots = mods
            .iter()
            .filter(|module| module.embedded.is_none())
            .map(|module| {
                let constraints = module
                    .depends
                    .iter()
                    .map(|(id, requirement)| {
                        format!("{id} {}", requirement.alternatives().join(" o "))
                    })
                    .chain(module.breaks.iter().map(|(id, requirement)| {
                        format!(
                            "conflicto con {id} {}",
                            requirement.alternatives().join(" o ")
                        )
                    }))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{} [{}]", module.source, constraints)
            })
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!(
            "{PROFILE}: las dependencias Fabric no tienen una selección compatible: {roots}"
        )
        .into());
    }

    let mut active = candidates
        .iter()
        .map(|module| module.embedded.is_none())
        .collect::<Vec<_>>();
    for index in nested_priority(&candidates) {
        let candidate = chosen[index];
        solver.assume(&[candidate]);
        active[index] = solver.solve()?;
        solver.assume(&[]);
        solver.add_clause(&[if active[index] { candidate } else { !candidate }]);
    }
    let mut reachable = Vec::with_capacity(mods.len());
    for (index, module) in mods.iter().enumerate() {
        reachable.push(
            active[candidate_for[index]]
                && module
                    .embedded
                    .as_ref()
                    .is_none_or(|embedded| reachable[embedded.parent]),
        );
    }
    let mut selected = vec![false; mods.len()];
    for group in origins {
        if let Some(index) = group.into_iter().find(|&index| reachable[index]) {
            selected[index] = true;
        }
    }
    Ok(selected)
}

fn group_identical(mods: &[Mod]) -> (Vec<Vec<usize>>, Vec<usize>) {
    let mut origins: Vec<Vec<usize>> = Vec::new();
    let mut candidate_for = Vec::with_capacity(mods.len());
    let mut hashes = BTreeMap::new();
    for (index, module) in mods.iter().enumerate() {
        let next = origins.len();
        let candidate = module.embedded.as_ref().map_or(next, |embedded| {
            *hashes.entry(embedded.sha256).or_insert(next)
        });
        if candidate == next {
            origins.push(Vec::new());
        }
        origins[candidate].push(index);
        candidate_for.push(candidate);
    }
    for group in &mut origins {
        group.sort_by_key(|&index| {
            let module = &mods[index];
            let depth = module.embedded.as_ref().map_or(0, |entry| entry.depth);
            (depth, module.source.as_str())
        });
    }
    (origins, candidate_for)
}

fn enforce_unique(solver: &mut Solver<'_>, mut choices: impl Iterator<Item = Lit>) {
    let Some(mut earlier) = choices.next() else {
        return;
    };
    let mut remaining = choices.peekable();
    while let Some(current) = remaining.next() {
        solver.add_clause(&[!earlier, !current]);
        if remaining.peek().is_some() {
            let previous = solver.new_lit();
            solver.add_clause(&[!current, previous]);
            solver.add_clause(&[!earlier, previous]);
            earlier = previous;
        }
    }
}

fn nested_priority(mods: &[&Mod]) -> Vec<usize> {
    let mut indices = mods
        .iter()
        .enumerate()
        .filter_map(|(index, module)| module.embedded.as_ref().map(|_| index))
        .collect::<Vec<_>>();
    indices.sort_by(|left, right| {
        let (left, right) = (&mods[*left], &mods[*right]);
        left.id
            .cmp(&right.id)
            .then_with(|| {
                left.embedded
                    .as_ref()
                    .unwrap()
                    .depth
                    .cmp(&right.embedded.as_ref().unwrap().depth)
            })
            .then_with(|| left.source.cmp(&right.source))
    });
    for group in indices.chunk_by_mut(|left, right| mods[*left].id == mods[*right].id) {
        // Fabric compares mixed semantic and opaque version strings pairwise.
        // Insertion gives deterministic priority without requiring a total order.
        for end in 1..group.len() {
            let current = group[end];
            let mut index = end;
            while index > 0
                && version::compare(&mods[current].version, &mods[group[index - 1]].version).is_gt()
            {
                group[index] = group[index - 1];
                index -= 1;
            }
            group[index] = current;
        }
    }
    indices
}
