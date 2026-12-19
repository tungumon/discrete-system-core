//! Private dense `Vec`-backed arena indexed by opaque integer ID handles.

use std::marker::PhantomData;

/// Dense cache-friendly arena storing fixed-set kernel elements privately.
#[derive(Clone, Debug)]
pub(crate) struct Arena<Id, T> {
    items: Vec<T>,
    _id: PhantomData<Id>,
}

impl<Id, T> Default for Arena<Id, T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Id, T> Arena<Id, T> {
    pub(crate) fn new() -> Self {
        Self {
            items: Vec::new(),
            _id: PhantomData,
        }
    }

    pub(crate) fn push(&mut self, item: T, make_id: impl FnOnce(usize) -> Id) -> Id {
        let idx = self.items.len();
        self.items.push(item);
        make_id(idx)
    }

    pub(crate) fn get(&self, idx: usize) -> Option<&T> {
        self.items.get(idx)
    }

    pub(crate) fn get_mut(&mut self, idx: usize) -> Option<&mut T> {
        self.items.get_mut(idx)
    }

    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }

    pub(crate) fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.items.iter_mut()
    }
}
