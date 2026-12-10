//! Host-only lifetime receipt ledger. This is not an I/O completion oracle.
//! A trusted broker must register before submission and acknowledge only after
//! the physical operation terminates. Dropping a receipt does not release it.
#![allow(dead_code)]

use std::{collections::HashMap, sync::Arc};

pub(crate) const MAX_EXTERNAL_COMPLETIONS: usize = 1024;

#[derive(Clone, Debug)]
pub(crate) struct ExternalCompletion {
    generation: u64,
    operation: u64,
    identity: Arc<()>,
}

pub(crate) struct CompletionLedger {
    generation: u64,
    limit: usize,
    pending: HashMap<u64, Arc<()>>,
}

impl CompletionLedger {
    pub(crate) fn new(generation: u64, limit: usize) -> Result<Self, &'static str> {
        if generation == 0 || !(1..=MAX_EXTERNAL_COMPLETIONS).contains(&limit) {
            return Err("invalid completion ledger limits");
        }
        Ok(Self { generation, limit, pending: HashMap::new() })
    }

    pub(crate) fn register(&mut self, operation: u64) -> Result<ExternalCompletion, &'static str> {
        if operation == 0 || self.pending.contains_key(&operation) {
            return Err("invalid or duplicate completion operation");
        }
        if self.pending.len() >= self.limit {
            return Err("external completion capacity exhausted");
        }
        let identity = Arc::new(());
        self.pending.insert(operation, Arc::clone(&identity));
        Ok(ExternalCompletion { generation: self.generation, operation, identity })
    }

    pub(crate) fn complete(&mut self, receipt: &ExternalCompletion) -> Result<(), &'static str> {
        if receipt.generation != self.generation ||
            !self.pending.get(&receipt.operation).is_some_and(|owner| Arc::ptr_eq(owner, &receipt.identity)) {
            return Err("stale, foreign or consumed completion receipt");
        }
        self.pending.remove(&receipt.operation);
        Ok(())
    }

    pub(crate) fn is_empty(&self) -> bool { self.pending.is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_duplicate_and_denial_preserve_pending_owners() {
        assert!(CompletionLedger::new(0, 1).is_err());
        assert!(CompletionLedger::new(1, 0).is_err());
        assert!(CompletionLedger::new(1, MAX_EXTERNAL_COMPLETIONS + 1).is_err());
        let mut l = CompletionLedger::new(7, 2).unwrap();
        assert!(l.register(0).is_err());
        let a = l.register(1).unwrap();
        assert!(l.register(1).is_err());
        let b = l.register(2).unwrap();
        assert!(l.register(3).is_err());
        assert_eq!(l.pending.len(), 2);
        l.complete(&a).unwrap();
        let c = l.register(3).unwrap();
        l.complete(&b).unwrap();
        l.complete(&c).unwrap();
        assert!(l.is_empty());
    }

    #[test]
    fn receipt_is_generation_and_instance_fenced_even_after_id_reuse() {
        let mut l = CompletionLedger::new(7, 2).unwrap();
        let mut peer = CompletionLedger::new(7, 2).unwrap();
        let mut successor = CompletionLedger::new(8, 2).unwrap();
        let a = l.register(1).unwrap();
        let other = peer.register(1).unwrap();
        let newer = successor.register(1).unwrap();
        assert!(l.complete(&other).is_err());
        assert!(l.complete(&newer).is_err());
        assert!(peer.complete(&a).is_err());
        assert!(successor.complete(&a).is_err());
        l.complete(&a).unwrap();
        let replacement = l.register(1).unwrap();
        assert!(l.complete(&a).is_err());
        assert!(!l.is_empty());
        l.complete(&replacement).unwrap();
        assert!(l.complete(&replacement).is_err());
        assert!(l.is_empty());
        assert!(!peer.is_empty());
        assert!(!successor.is_empty());
    }

    #[test]
    fn lost_receipt_does_not_implicitly_release_physical_owner() {
        let mut l = CompletionLedger::new(7, 1).unwrap();
        let a = l.register(1).unwrap();
        let callback = a.clone();
        drop(a);
        assert!(!l.is_empty());
        assert!(l.register(2).is_err());
        l.complete(&callback).unwrap();
        assert!(l.is_empty());
    }
}
