use std::collections::{BTreeMap, VecDeque};

use des_ir::{BlockId, EntityId, Value};

pub(crate) type Payload = BTreeMap<String, Value>;
pub(crate) type Address = (String, Option<String>);
pub(crate) type Waiter = (BlockId, EntityId);

#[derive(Debug, Default)]
pub(crate) struct SignalBroker {
    waiters: BTreeMap<Address, VecDeque<Waiter>>,
    buffered: BTreeMap<String, VecDeque<(Option<String>, Payload)>>,
    pending: BTreeMap<u64, (Address, Payload)>,
    next_id: u64,
}

impl SignalBroker {
    pub(crate) fn enqueue(&mut self, address: Address, payload: Payload) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.insert(id, (address, payload));
        id
    }

    pub(crate) fn take_delivery(&mut self, id: u64) -> Option<(Address, Payload)> {
        self.pending.remove(&id)
    }

    pub(crate) fn wait(&mut self, address: Address, waiter: Waiter) -> Option<Payload> {
        if let Some(payloads) = self.buffered.get_mut(&address.0) {
            let first = payloads
                .iter()
                .position(|(key, _)| address.1.is_none() || address.1 == *key);
            if let Some((_, payload)) = first.and_then(|index| payloads.remove(index)) {
                if payloads.is_empty() {
                    self.buffered.remove(&address.0);
                }
                return Some(payload);
            }
        }
        self.waiters.entry(address).or_default().push_back(waiter);
        None
    }

    pub(crate) fn deliver(
        &mut self,
        address: Address,
        payload: Payload,
    ) -> Option<(Waiter, Payload)> {
        let channel_only = (address.0.clone(), None);
        if let Some(waiter) = self.pop_waiter(&address).or_else(|| {
            address.1.as_ref()?;
            self.pop_waiter(&channel_only)
        }) {
            return Some((waiter, payload));
        }
        self.buffered
            .entry(address.0)
            .or_default()
            .push_back((address.1, payload));
        None
    }

    fn pop_waiter(&mut self, address: &Address) -> Option<Waiter> {
        if let Some(waiters) = self.waiters.get_mut(address) {
            let waiter = waiters.pop_front();
            if waiters.is_empty() {
                self.waiters.remove(address);
            }
            waiter
        } else {
            None
        }
    }

    pub(crate) fn remove_waiter(&mut self, address: &Address, waiter: Waiter) {
        if let Some(waiters) = self.waiters.get_mut(address) {
            waiters.retain(|candidate| *candidate != waiter);
            if waiters.is_empty() {
                self.waiters.remove(address);
            }
        }
    }
}
