//! A scope is grounded, stripped of all competing claimants, then grounded again.
use domain::{PluginFaultDiagnosis, PluginFaultDomain, PluginQuarantineReasonCode as Reason};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
mod extraction;
mod grounding;
use grounding::Graph;
#[cfg(test)]
mod _tests;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScopeExclusiveKey {
    Family {
        organization: String,
        plugin_code: String,
    },
    Module(String),
    Contribution(String),
    ExtensionPoint(String),
    OverridePoint(String),
    HttpRoute {
        method: String,
        normalized_path: String,
    },
    Interface(String),
    SettingsFeature(String),
    ShellSurface(String),
}
impl ScopeExclusiveKey {
    pub fn http_route(method: &str, path: &str) -> Self {
        let normalized_path = path
            .split('/')
            .map(|s| {
                if s.starts_with("{*") && s.ends_with('}') {
                    "{*}"
                } else if s.starts_with(':') || (s.starts_with('{') && s.ends_with('}')) {
                    ":{}"
                } else {
                    s
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        Self::HttpRoute {
            method: method.to_ascii_uppercase(),
            normalized_path,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Symbol {
    Family(String, String),
    Module(String, String),
    ExtensionPoint(String),
    Contribution(String),
    Resource(String, String, String),
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RecordBinding {
    pub collection_code: String,
    pub id_field: String,
}
/// Ordered export descriptor. `true` means write access in addition to read.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct ResourceGrant {
    pub collections: BTreeMap<String, bool>,
    pub records: BTreeMap<String, RecordBinding>,
    pub credentials: Option<bool>,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProviderKey {
    pub symbol: Symbol,
    pub export: Option<ResourceGrant>,
}
impl From<Symbol> for ProviderKey {
    fn from(symbol: Symbol) -> Self {
        Self {
            symbol,
            export: None,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeRequirement {
    Symbol(Symbol),
    Resource {
        symbol: Symbol,
        collections: BTreeMap<String, bool>,
        records: BTreeMap<String, RecordBinding>,
        credentials: Option<bool>,
    },
}
impl ScopeRequirement {
    fn symbol(&self) -> &Symbol {
        match self {
            Self::Symbol(s) | Self::Resource { symbol: s, .. } => s,
        }
    }
    fn matches(&self, p: &ProviderKey) -> bool {
        if self.symbol() != &p.symbol {
            return false;
        }
        match self {
            Self::Symbol(_) => true,
            Self::Resource {
                collections,
                records,
                credentials,
                ..
            } => p.export.as_ref().is_some_and(|g| {
                collections
                    .iter()
                    .all(|(k, w)| g.collections.get(k).is_some_and(|a| !*w || *a))
                    && credentials.is_none_or(|w| g.credentials.is_some_and(|a| !w || a))
                    && records
                        .iter()
                        .all(|(code, binding)| g.records.get(code) == Some(binding))
                    && g.records.iter().all(|(code, binding)| {
                        !collections.contains_key(&binding.collection_code)
                            || records.contains_key(code)
                    })
            }),
        }
    }
}
#[derive(Debug, Clone)]
pub struct ScopeCandidate {
    pub id: Uuid,
    pub unary_fault: Option<PluginFaultDiagnosis>,
    pub claimed_keys: BTreeSet<ScopeExclusiveKey>,
    pub provided_symbols: BTreeSet<ProviderKey>,
    pub requirements: Vec<ScopeRequirement>,
}
/// The resolved requirement edges stay with the result so runtime pruning uses exactly the same input.
#[derive(Debug)]
pub struct ScopeSolution {
    pub admitted_order: Vec<Uuid>,
    pub quarantined: BTreeMap<Uuid, PluginFaultDiagnosis>,
    graph: Graph,
}
fn graph_fault(reason_code: Reason) -> PluginFaultDiagnosis {
    PluginFaultDiagnosis {
        fault_domain: PluginFaultDomain::Graph,
        reason_code,
        detail: None,
    }
}
pub fn solve_scope_composition(
    base_keys: &BTreeSet<ScopeExclusiveKey>,
    base_providers: &BTreeSet<ProviderKey>,
    candidates: &[ScopeCandidate],
) -> ScopeSolution {
    let graph = Graph::new(candidates, base_providers);
    let mut quarantined = BTreeMap::new();
    for c in candidates {
        if let Some(f) = c.unary_fault.clone().or_else(|| {
            (!base_keys.is_disjoint(&c.claimed_keys)).then(|| graph_fault(Reason::ResourceConflict))
        }) {
            quarantined.insert(c.id, f);
        }
    }
    let grounded = graph.ground(&quarantined);
    graph.diagnose(&grounded, &mut quarantined);
    let mut owners = BTreeMap::new();
    for c in candidates
        .iter()
        .filter(|c| !quarantined.contains_key(&c.id))
        .collect::<Vec<_>>()
    {
        for k in &c.claimed_keys {
            if let Some(prev) = owners.insert(k, c.id) {
                quarantined.insert(prev, graph_fault(Reason::ResourceConflict));
                quarantined.insert(c.id, graph_fault(Reason::ResourceConflict));
            }
        }
    }
    let admitted_order = graph.ground(&quarantined);
    let mut result = ScopeSolution {
        admitted_order,
        quarantined,
        graph,
    };
    result.mark_pruned(grounded);
    result
}
impl ScopeSolution {
    fn mark_pruned(&mut self, previous: Vec<Uuid>) {
        let live: BTreeSet<_> = self.admitted_order.iter().copied().collect();
        for id in previous {
            if !live.contains(&id) {
                self.quarantined
                    .entry(id)
                    .or_insert_with(|| graph_fault(Reason::DependencyQuarantined));
            }
        }
    }
}
pub fn prune_runtime_failures(
    mut solution: ScopeSolution,
    failed_with_diagnosis: &BTreeMap<Uuid, PluginFaultDiagnosis>,
) -> ScopeSolution {
    let previous = std::mem::take(&mut solution.admitted_order);
    for id in &previous {
        if let Some(d) = failed_with_diagnosis.get(id) {
            solution.quarantined.insert(*id, d.clone());
        }
    }
    solution.admitted_order = solution.graph.ground(&solution.quarantined);
    solution.mark_pruned(previous);
    solution
}
