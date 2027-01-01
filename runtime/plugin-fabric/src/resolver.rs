//! UCES Dependency Resolver: deterministic topological ordering, cycle detection,
//! missing-dependency detection, and reverse-dependency lookup for cascading quarantine.

use crate::{ApfError, PluginRegistry, Result};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Visiting,
    Visited,
}

/// Compute a deterministic topological load/activation order for `roots` and all their
/// transitive dependencies. Dependencies always appear before their dependents.
///
/// Fails closed on:
/// - Missing plugin or missing dependency -> `ApfError::MissingDependency`
/// - Any cycle (including self-cycle `A -> A`) -> `ApfError::CyclicDependency`
pub fn resolve_order(registry: &PluginRegistry, roots: &[String]) -> Result<Vec<String>> {
    let mut state: BTreeMap<String, VisitState> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    let mut order: Vec<String> = Vec::new();

    // Sort deduplicated roots for deterministic output regardless of input order.
    let mut sorted_roots: Vec<&String> = roots.iter().collect();
    sorted_roots.sort();
    sorted_roots.dedup();

    for root in sorted_roots {
        if registry.get(root).is_none() {
            return Err(ApfError::MissingDependency {
                plugin_id: "<root>".into(),
                dependency: root.clone(),
            });
        }
        visit(registry, root, &mut state, &mut stack, &mut order)?;
    }

    Ok(order)
}

fn visit(
    registry: &PluginRegistry,
    id: &str,
    state: &mut BTreeMap<String, VisitState>,
    stack: &mut Vec<String>,
    order: &mut Vec<String>,
) -> Result<()> {
    match state.get(id) {
        Some(VisitState::Visited) => return Ok(()),
        Some(VisitState::Visiting) => {
            let start = stack.iter().position(|s| s == id).unwrap_or(0);
            let mut cycle = stack[start..].to_vec();
            cycle.push(id.to_string());
            return Err(ApfError::CyclicDependency { cycle });
        }
        None => {}
    }

    let rec = registry
        .get(id)
        .ok_or_else(|| ApfError::MissingDependency {
            plugin_id: stack.last().cloned().unwrap_or_else(|| "<root>".into()),
            dependency: id.to_string(),
        })?;

    state.insert(id.to_string(), VisitState::Visiting);
    stack.push(id.to_string());

    let mut deps: Vec<&String> = rec.manifest.dependencies.iter().collect();
    deps.sort();
    deps.dedup();

    for dep in deps {
        if registry.get(dep).is_none() {
            return Err(ApfError::MissingDependency {
                plugin_id: id.to_string(),
                dependency: dep.clone(),
            });
        }
        visit(registry, dep, state, stack, order)?;
    }

    stack.pop();
    state.insert(id.to_string(), VisitState::Visited);
    order.push(id.to_string());
    Ok(())
}

/// Return all plugins in `registry` that transitively depend on `target_id`,
/// sorted deterministically (excluding `target_id` itself).
pub fn dependents_of(registry: &PluginRegistry, target_id: &str) -> Vec<String> {
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut frontier: Vec<String> = vec![target_id.to_string()];

    while let Some(current) = frontier.pop() {
        for (id, rec) in registry.iter() {
            if id == target_id || visited.contains(id) {
                continue;
            }
            if rec.manifest.dependencies.iter().any(|d| d == &current) {
                visited.insert(id.clone());
                frontier.push(id.clone());
            }
        }
    }

    visited.into_iter().collect()
}
