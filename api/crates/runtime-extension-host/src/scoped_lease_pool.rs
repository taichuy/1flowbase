//! Scope keys are local to their installation registry. Admission and retirement
//! run under the registry's existing exclusive borrow, never across a worker await.
use std::{borrow::Borrow, collections::HashMap, hash::Hash, ops::Deref};

#[derive(Debug)]
pub(crate) struct ScopedLeasePool<K, V>(HashMap<K, V>);
impl<K, V> Default for ScopedLeasePool<K, V> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}
impl<K, V> Deref for ScopedLeasePool<K, V> {
    type Target = HashMap<K, V>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl<K: Eq + Hash, V> ScopedLeasePool<K, V> {
    pub(crate) fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.0.insert(key, value)
    }
    pub(crate) fn acquire<Q: ?Sized + Hash + Eq + ToOwned<Owned = K>, E>(
        &mut self,
        key: &Q,
        create: impl FnOnce() -> Result<V, E>,
    ) -> Result<V, E>
    where
        K: Borrow<Q>,
        V: Clone,
    {
        if let Some(value) = self.0.get(key) {
            return Ok(value.clone());
        }
        let value = create()?;
        self.insert(key.to_owned(), value.clone());
        Ok(value)
    }
    pub(crate) fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        self.0.get_mut(key)
    }
    pub(crate) fn current_mut(
        &mut self,
        key: &K,
        current: impl FnOnce(&V) -> bool,
    ) -> Option<&mut V> {
        self.0.get_mut(key).filter(|v| current(v))
    }
    pub(crate) fn remove_if(&mut self, key: &K, current: impl FnOnce(&V) -> bool) -> Option<V> {
        self.current_mut(key, current)?;
        self.0.remove(key)
    }
    pub(crate) fn revoke<Q: ?Sized + Hash + Eq>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        self.0.remove(key)
    }
    pub(crate) fn retain(&mut self, f: impl FnMut(&K, &mut V) -> bool) {
        self.0.retain(f)
    }
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.0.iter_mut()
    }
}
#[cfg(test)]
#[path = "_tests/scoped_lease_pool.rs"]
mod tests;
