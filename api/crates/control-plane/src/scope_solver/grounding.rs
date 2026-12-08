use super::*;
use std::collections::VecDeque;
/// An edge terminates at one OR-clause; each consumer requires all its clauses.
#[derive(Debug, Default)]
pub(super) struct Graph {
    pending: BTreeMap<Uuid, usize>,
    consumers: Vec<Uuid>,
    alternatives: Vec<usize>,
    wakes: BTreeMap<Uuid, Vec<usize>>,
}
impl Graph {
    pub(super) fn new(nodes: &[ScopeCandidate], base: &BTreeSet<ProviderKey>) -> Self {
        let mut offers = BTreeMap::<&Symbol, Vec<(Option<Uuid>, &ProviderKey)>>::new();
        for (owner, p) in base.iter().map(|p| (None, p)).chain(
            nodes
                .iter()
                .flat_map(|c| c.provided_symbols.iter().map(move |p| (Some(c.id), p))),
        ) {
            offers.entry(&p.symbol).or_default().push((owner, p));
        }
        let mut graph = Self::default();
        for c in nodes {
            let mut pending = 0;
            for r in &c.requirements {
                let self_family = match r.symbol() {
                    Symbol::Family(o, k) | Symbol::Resource(o, k, _) => {
                        c.claimed_keys.contains(&ScopeExclusiveKey::Family {
                            organization: o.clone(),
                            plugin_code: k.clone(),
                        })
                    }
                    _ => false,
                };
                let providers = offers
                    .get(r.symbol())
                    .into_iter()
                    .flatten()
                    .filter(|(_, p)| !self_family && r.matches(p));
                if providers.clone().any(|(owner, _)| owner.is_none()) {
                    continue;
                }
                let slot = graph.consumers.len();
                let mut alternatives = 0;
                for id in providers
                    .filter_map(|(owner, _)| *owner)
                    .filter(|id| id != &c.id)
                {
                    graph.wakes.entry(id).or_default().push(slot);
                    alternatives += 1;
                }
                graph.consumers.push(c.id);
                graph.alternatives.push(alternatives);
                pending += 1;
            }
            graph.pending.insert(c.id, pending);
        }
        graph
    }
    pub(super) fn ground(&self, denied: &BTreeMap<Uuid, PluginFaultDiagnosis>) -> Vec<Uuid> {
        let mut pending = self.pending.clone();
        let mut satisfied = vec![false; self.consumers.len()];
        let mut ready: BTreeSet<_> = pending
            .iter()
            .filter(|(id, n)| **n == 0 && !denied.contains_key(*id))
            .map(|(id, _)| *id)
            .collect();
        let mut order = Vec::new();
        while let Some(id) = ready.pop_first() {
            order.push(id);
            for &slot in self.wakes.get(&id).into_iter().flatten() {
                if std::mem::replace(&mut satisfied[slot], true) {
                    continue;
                }
                let consumer = self.consumers[slot];
                let n = pending.get_mut(&consumer).expect("indexed consumer");
                *n -= 1;
                if *n == 0 && !denied.contains_key(&consumer) {
                    ready.insert(consumer);
                }
            }
        }
        order
    }
    pub(super) fn diagnose(
        &self,
        order: &[Uuid],
        denied: &mut BTreeMap<Uuid, PluginFaultDiagnosis>,
    ) {
        let mut alternatives = self.alternatives.clone();
        for (slot, &n) in alternatives.iter().enumerate() {
            if n == 0 {
                denied
                    .entry(self.consumers[slot])
                    .or_insert_with(|| graph_fault(Reason::DependencyMissing));
            }
        }
        let mut dead: VecDeque<_> = denied.keys().copied().collect();
        while let Some(id) = dead.pop_front() {
            for &slot in self.wakes.get(&id).into_iter().flatten() {
                alternatives[slot] -= 1;
                if alternatives[slot] == 0 {
                    let consumer = self.consumers[slot];
                    if let std::collections::btree_map::Entry::Vacant(e) = denied.entry(consumer) {
                        e.insert(graph_fault(Reason::DependencyQuarantined));
                        dead.push_back(consumer);
                    }
                }
            }
        }
        let live: BTreeSet<_> = order.iter().collect();
        for id in self.pending.keys() {
            if !live.contains(id) {
                denied
                    .entry(*id)
                    .or_insert_with(|| graph_fault(Reason::DependencyCycle));
            }
        }
    }
}
