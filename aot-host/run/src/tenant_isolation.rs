//! Experimental native Wasmtime tenant compartments.
//!
//! A tenant owns exactly one Wasmtime Store and Instance. Stores isolate
//! WebAssembly objects and linear memories; a shared Engine/Module contains
//! compiled code, not tenant-owned mutable guest memory.
//!
//! Security scope: in-process Wasm sandbox only. This does not isolate the
//! host kernel, Wasmtime native code, process RSS, or a compromised embedding.
//! A caller-controlled SHA-256 is NOT artifact authorization. Production AOT
//! execution stays disabled until authenticated deployment and OS supervision.
// NOTE: a fresh Store/tenant gets an initial finite fuel budget. Repeated
// invoke calls conserve that logical budget: yielding, polling and retrying
// cannot restore charged fuel. This does not turn Wasmtime instruction-level
// metering into a 128/512-iteration sampling scheme.

use std::collections::HashMap;
use std::error::Error;
use std::sync::Arc;
use crate::durable_lock_queues::{ActorKey, Ticket, DurableLockQueues, Limits as DurableQueueLimits};
use crate::completion_ledger::{CompletionLedger, ExternalCompletion, MAX_EXTERNAL_COMPLETIONS};
use wasmtime::{Engine, Instance, Module, Store, StoreLimits, StoreLimitsBuilder};

type Failure = Box<dyn Error>;
const MAX_TENANTS: usize = 32;
use crate::tenant_fuel::{MAX_FUEL, admitted_call_fuel, checked_initial_fuel, debit_used_fuel};
const GUEST_MEMORY_BYTES: usize = 2 * 65536;

// Private Arc identity cannot be reconstructed from an untrusted tenant ID
// and generation. This is an in-process host capability, NOT network auth.
#[derive(Clone)]
pub struct TenantHandle {
    id: String,
    generation: u64,
    identity: Arc<()>,
}

/// Canonical AttoLang opaque per-tenant-generation handle.
/// Existing TenantHandle remains valid; this alias is NOT a new sandbox.
pub type TenantVMHandle = TenantHandle;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Running,
    Quiescing,
}

struct Tenant {
    generation: u64,
    identity: Arc<()>,
    phase: Phase,
    store: Store<StoreLimits>,
    instance: Instance,
    // Conserved across all calls; scheduler handoffs must never mint new fuel.
    remaining_fuel: u64,
    // Not guest-reachable. Scheduler-issued actor capability required before use.
    durable: DurableLockQueues,
    completions: CompletionLedger,
    #[cfg(unix)]
    pending_read: Option<PendingRead>,
}

#[cfg(unix)]
struct PendingRead {
    // Private descriptor for requesting read shutdown, never a completion token.
    cancel: std::os::unix::net::UnixStream,
    receipt: ExternalCompletion,
    worker: std::thread::JoinHandle<std::io::Result<[u8; 4]>>,
}

impl Tenant {
    fn ownership_drained(&self) -> bool {
        #[cfg(unix)]
        if self.pending_read.is_some() { return false; }
        self.durable.drained() && self.completions.is_empty()
    }
    fn has_ownership_debt(&self) -> bool {
        #[cfg(unix)]
        if self.pending_read.is_some() { return true; }
        !self.durable.ownership_empty() || !self.completions.is_empty()
    }
}

pub struct TenantRegistry {
    engine: Engine,
    module: Module,
    tenants: HashMap<String, Tenant>,
    accepting: bool,
    next_generation: u64,
    max_tenants: usize,
    memory_limit_bytes: usize,
    initial_fuel: u64,
}

// This is an in-process, compiler-free experimental host, not a durable
// external broker. Dropping a registry with outstanding work is an ownership
// contract violation. Do not unwind or silently release live Stores: terminate
// the process instead. Production must supervise the process and reconcile
// external resources independently; abort is not a physical completion receipt.
impl Drop for TenantRegistry {
    fn drop(&mut self) {
        self.begin_registry_shutdown();
        if self.tenants.values().any(|tenant| tenant.has_ownership_debt())
        {
            // No logging, user callback, allocation or blocking I/O in this
            // fatal path: stderr itself could be locked or backpressured.
            std::process::abort();
        }
    }
}

fn valid_tenant_id(id: &str) -> bool {
    // Dot path components must not be usable as tenant identities, even
    // though this in-memory registry does not currently expose filesystem I/O.
    // Reserving them avoids authority/path collisions in future durable hosts.
    id != "." && id != ".." &&
        (1..=128).contains(&id.len()) &&
        id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

impl TenantRegistry {
    pub fn new(engine: Engine, module: Module, max_tenants: usize) -> Result<Self, Failure> {
        Self::with_memory_limit(engine, module, max_tenants, GUEST_MEMORY_BYTES)
    }

    // Debug-only guest execution: a small lifetime budget makes repeated
    // successful calls measurably exhaust the same finite Store quota.
    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub fn new_for_fuel_conservation_smoke(engine: Engine, module: Module, max_tenants: usize) -> Result<Self, Failure> {
        Self::with_resource_limits(engine, module, max_tenants, GUEST_MEMORY_BYTES, 1_024)
    }

    // Debug-only regression: guest may grow to two pages but its Store is
    // restricted to one. Do not expose a custom Store cap in production.
    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub fn new_for_growth_smoke(engine: Engine, module: Module, max_tenants: usize) -> Result<Self, Failure> {
        Self::with_memory_limit(engine, module, max_tenants, GUEST_MEMORY_BYTES / 2)
    }

    fn with_memory_limit(engine: Engine, module: Module, max_tenants: usize, memory_limit_bytes: usize) -> Result<Self, Failure> {
        Self::with_resource_limits(engine, module, max_tenants, memory_limit_bytes, MAX_FUEL)
    }

    fn with_resource_limits(engine: Engine, module: Module, max_tenants: usize, memory_limit_bytes: usize, initial_fuel: u64) -> Result<Self, Failure> {
        if initial_fuel == 0 || initial_fuel > MAX_FUEL {
            return Err("invalid initial tenant fuel".into());
        }
        if !(1..=MAX_TENANTS).contains(&max_tenants) {
            return Err("invalid tenant admission capacity".into());
        }
        if memory_limit_bytes != GUEST_MEMORY_BYTES && memory_limit_bytes != GUEST_MEMORY_BYTES / 2 {
            return Err("invalid tenant memory limit".into());
        }
        // In addition to trusted precompile-time byte admission, refuse host
        // imports, shared exported memory and unexpected exported capabilities.
        crate::profile::check_abi(&module)?;
        Ok(Self {
            engine,
            module,
            tenants: HashMap::new(),
            accepting: true,
            next_generation: 1,
            max_tenants,
            memory_limit_bytes,
            initial_fuel,
        })
    }

    /// Canonical admission spelling for the existing bounded Wasmtime
    /// Store/Instance prototype. This is NOT a compiled actor VM proof.
    pub fn admit_tenant_vm(&mut self, id: &str) -> Result<TenantVMHandle, Failure> {
        self.admit(id)
    }

    pub fn admit(&mut self, id: &str) -> Result<TenantHandle, Failure> {
        if !self.accepting {
            return Err("tenant registry is closed".into());
        }
        if !valid_tenant_id(id) {
            return Err("invalid tenant ID".into());
        }
        if self.tenants.contains_key(id) {
            return Err("tenant already admitted".into());
        }
        if self.tenants.len() >= self.max_tenants {
            return Err("tenant capacity exhausted".into());
        }
        let next = self.next_generation.checked_add(1)
            .ok_or("tenant generation exhausted")?;
        let generation = self.next_generation;

        // Prepare the entire compartment BEFORE publishing the handle.
        // Each tenant gets a distinct Store and a distinct Wasm Instance.
        let limits = StoreLimitsBuilder::new()
            .memory_size(self.memory_limit_bytes)
            .memories(1)
            .tables(0)
            .instances(1)
            // A guest that exceeds the memory cap must trap, not continue
            // after a failed memory.grow with a -1 sentinel.
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(&self.engine, limits);
        store.limiter(|limits| limits);
        // Fuel applies during instantiation as well. The admitted scalar
        // profile forbids start sections. Each call gets no more than the
        // tenant's unspent lifetime balance; it never resets tenant fuel.
        store.set_fuel(self.initial_fuel)?;
        let instance = Instance::new(&mut store, &self.module, &[])?;
        // Preserve any instantiation charge instead of assigning fresh fuel.
        let remaining_fuel = checked_initial_fuel(self.initial_fuel, store.get_fuel()?)?;
        let identity = Arc::new(());
        let handle = TenantHandle {
            id: id.to_string(),
            generation,
            identity: Arc::clone(&identity),
        };
        let durable = DurableLockQueues::new(generation, DurableQueueLimits::default())?;
        let completions = CompletionLedger::new(generation, MAX_EXTERNAL_COMPLETIONS)?;
        self.tenants.insert(id.to_string(), Tenant {
            generation,
            identity,
            phase: Phase::Running,
            store,
            instance,
            remaining_fuel,
            durable,
            completions,
            #[cfg(unix)]
            pending_read: None,
        });
        self.next_generation = next;
        Ok(handle)
    }

    fn checked_mut(&mut self, handle: &TenantHandle) -> Result<&mut Tenant, Failure> {
        let tenant = self.tenants.get_mut(&handle.id)
            .ok_or("stale or unknown tenant handle")?;
        if tenant.generation != handle.generation ||
            !Arc::ptr_eq(&tenant.identity, &handle.identity)
        {
            return Err("stale or forged tenant handle".into());
        }
        Ok(tenant)
    }

    // Trusted synchronous broker only. A ticket does not prove external completion.
    pub(crate) fn enqueue_host_work(&mut self, handle: &TenantHandle, actor: ActorKey,
        lock: u64, operation: u64, bytes: usize) -> Result<(Ticket, bool), Failure> {
        if !self.accepting { return Err("tenant registry admission closed".into()); }
        let tenant = self.checked_mut(handle)?;
        if tenant.phase != Phase::Running { return Err("tenant is quiescing".into()); }
        Ok(tenant.durable.enqueue(actor, lock, operation, bytes)?)
    }
    pub(crate) fn claim_host_work(&mut self, handle: &TenantHandle,
        ticket: Ticket) -> Result<bool, Failure> {
        let tenant = self.checked_mut(handle)?;
        if tenant.phase != Phase::Running { return Err("tenant is quiescing".into()); }
        Ok(tenant.durable.claim(ticket)?)
    }
    // Caller must independently establish physical completion before invoking.
    pub(crate) fn finish_host_work(&mut self, handle: &TenantHandle,
        ticket: Ticket) -> Result<Option<Ticket>, Failure> {
        Ok(self.checked_mut(handle)?.durable.finish(ticket)?)
    }
    pub(crate) fn cancel_host_head(&mut self, handle: &TenantHandle,
        ticket: Ticket) -> Result<Option<Ticket>, Failure> {
        Ok(self.checked_mut(handle)?.durable.cancel_head(ticket)?)
    }
    pub(crate) fn cancel_host_waiter(&mut self, handle: &TenantHandle,
        ticket: Ticket) -> Result<(), Failure> {
        Ok(self.checked_mut(handle)?.durable.cancel_waiter(ticket)?)
    }

    pub fn invoke(&mut self, handle: &TenantHandle, fuel: u64) -> Result<i64, Failure> {
        self.invoke_with_checkpoint(handle, fuel, |_| Ok(()))
    }

    // Private synchronous checkpoint hook. The ordinary path is a no-op;
    // only the gated development smoke below supplies injected failures.
    fn invoke_with_checkpoint(
        &mut self, handle: &TenantHandle, fuel: u64,
        mut checkpoint: impl FnMut(u8) -> Result<(), Failure>,
    ) -> Result<i64, Failure> {
        // Validate before looking up a tenant; invalid host requests never
        // consume another tenant's quota.
        if !(1..=MAX_FUEL).contains(&fuel) {
            return Err("tenant fuel outside admission bounds".into());
        }
        let tenant = self.checked_mut(handle)?;
        if tenant.phase != Phase::Running {
            return Err("tenant is quiescing".into());
        }
        // All errors after the host has authorized an execution attempt
        // must pass through one cleanup path. In particular, do NOT use
        // '?' directly on set_fuel or get_typed_func outside the closure:
        // doing so skips the retirement or quarantine below.
        let outcome = (|| -> Result<i64, Failure> {
            checkpoint(0)?;
            let granted = admitted_call_fuel(tenant.remaining_fuel, fuel)?;
            checkpoint(1)?;
            tenant.store.set_fuel(granted)?;
            checkpoint(2)?;
            let main = tenant.instance
                .get_typed_func::<(), i64>(&mut tenant.store, "main")?;
            checkpoint(3)?;
            let output = main.call(&mut tenant.store, ())?;
            checkpoint(4)?;
            let unused = tenant.store.get_fuel()?;
            checkpoint(5)?;
            debit_used_fuel(&mut tenant.remaining_fuel, granted, unused)?;
            Ok(output)
        })();

        // A failed authorized invocation closes guest admission immediately.
        // Only empty durable queues and external completion ledgers permit Store retirement.
        // Otherwise quarantine in Quiescing: do not silently discard pending
        // host work or free the tenant slot. No guest call can reopen it.
        if outcome.is_err() {
            tenant.durable.quiesce();
            tenant.phase = Phase::Quiescing;
            if tenant.ownership_drained() {
                self.tenants.remove(&handle.id);
            }
        }
        outcome
    }

    // Exercise the actual registry retirement path using an already admitted
    // counter AOT fixture. No hook is exposed to guests or ordinary callers.
    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub fn invocation_fault_smoke(&mut self, fuel: u64) -> Result<(), Failure> {
        let peer = self.admit("fault-peer")?;
        if self.invoke(&peer, fuel)? != 1 {
            return Err("fault smoke requires counter guest".into());
        }
        for stage in 0_u8..6 {
            let old = self.admit("fault-target")?;
            let before = self.checked_mut(&peer)?.remaining_fuel;
            let mut visited = Vec::new();
            let result = self.invoke_with_checkpoint(&old, fuel, |at| {
                visited.push(at);
                if at == stage { Err("injected invocation checkpoint".into()) }
                else { Ok(()) }
            });
            match result {
                Err(e) if e.to_string() == "injected invocation checkpoint" => (),
                _ => return Err("wrong fault result".into()),
            }
            if visited != (0..=stage).collect::<Vec<_>>() ||
                self.active_tenants() != 1 ||
                self.checked_mut(&peer)?.remaining_fuel != before ||
                self.invoke(&old, fuel).is_ok() {
                return Err("fault retirement, ordering or peer isolation failed".into());
            }
            let fresh = self.admit("fault-target")?;
            if fresh.generation == old.generation ||
                self.invoke(&old, fuel).is_ok() ||
                self.invoke(&fresh, fuel)? != 1 ||
                self.invoke(&peer, fuel)? != i64::from(stage) + 2 {
                return Err("fault smoke stale identity or counter isolation failed".into());
            }
            self.begin_shutdown(&fresh)?;
            self.destroy(&fresh)?;
        }
        // Corrupt logical balances directly, then exercise the real public
        // invoke path rather than satisfying an injected error predicate.
        for balance in [0, MAX_FUEL + 1, u64::MAX] {
            let old = self.admit("fault-target")?;
            self.checked_mut(&old)?.remaining_fuel = balance;
            let expected = if balance == 0 { "tenant fuel exhausted" }
                           else { "invalid tenant lifetime fuel balance" };
            let before = self.checked_mut(&peer)?.remaining_fuel;
            match self.invoke(&old, fuel) {
                Err(e) if e.to_string() == expected => (),
                _ => return Err("wrong corrupt-balance result".into()),
            }
            if self.active_tenants() != 1 ||
                self.checked_mut(&peer)?.remaining_fuel != before ||
                self.invoke(&old, fuel).is_ok() {
                return Err("corrupt balance retirement failed".into());
            }
        }
        let before = self.checked_mut(&peer)?.remaining_fuel;
        for invalid in [0, MAX_FUEL + 1, u64::MAX] {
            if self.invoke(&peer, invalid).is_ok() ||
                self.checked_mut(&peer)?.remaining_fuel != before ||
                self.active_tenants() != 1 {
                return Err("invalid request changed live tenant".into());
            }
        }
        // An injected failure with a claimed durable operation must close
        // guest calls but retain the slot and ticket until explicit completion.
        let held = self.admit("fault-target")?;
        let actor = crate::durable_lock_queues::ActorKey::host_issued(1, 1)?;
        let (ticket, _) = self.checked_mut(&held)?.durable.enqueue(actor, 1, 1, 1)?;
        if !self.checked_mut(&held)?.durable.claim(ticket)? {
            return Err("fault smoke could not claim ticket".into());
        }
        let before = self.checked_mut(&peer)?.remaining_fuel;
        let result = self.invoke_with_checkpoint(&held, fuel, |_| Err("durable fault".into()));
        if !matches!(result, Err(ref e) if e.to_string() == "durable fault") ||
            self.active_tenants() != 2 || self.invoke(&held, fuel).is_ok() ||
            self.admit("fault-target").is_ok() || self.destroy(&held).is_ok() ||
            self.checked_mut(&peer)?.remaining_fuel != before {
            return Err("failed invocation discarded or reopened durable work".into());
        }
        self.checked_mut(&held)?.durable.finish(ticket)?;
        self.destroy(&held)?;
        let fresh = self.admit("fault-target")?;
        if fresh.generation == held.generation || self.invoke(&held, fuel).is_ok() ||
            self.invoke(&fresh, fuel)? != 1 {
            return Err("drained quarantine failed stale-handle fencing".into());
        }
        self.begin_shutdown(&fresh)?;
        self.destroy(&fresh)?;
        if self.invoke(&peer, fuel)? != 8 {
            return Err("peer counter corrupted".into());
        }
        self.begin_shutdown(&peer)?;
        self.destroy(&peer)?;
        if self.active_tenants() != 0 { return Err("fault smoke leaked stores".into()); }
        Ok(())
    }

    // Trusted host broker only: register before submitting external work.
    // This token pins lifetime in the registry; it conveys no Store access.
    // The owner must keep the registry alive until all operations complete.
    pub(crate) fn register_external(&mut self, handle: &TenantHandle, operation: u64)
        -> Result<ExternalCompletion, Failure>
    {
        let tenant = self.checked_mut(handle)?;
        if tenant.phase != Phase::Running {
            return Err("tenant is quiescing".into());
        }
        Ok(tenant.completions.register(operation)?)
    }

    // Only the trusted physical-completion path may acknowledge this receipt.
    // A cancellation request or dropped receipt is not completion.
    pub(crate) fn complete_external(&mut self, handle: &TenantHandle, receipt: &ExternalCompletion)
        -> Result<(), Failure>
    {
        let tenant = self.checked_mut(handle)?;
        Ok(tenant.completions.complete(receipt)?)
    }

    /// Experimental host-only socket broker: one outstanding read per tenant.
    /// Worker owns the socket and fixed buffer, never guest memory or a Store.
    /// The receipt and JoinHandle remain private to the registry. The caller
    /// cannot settle this owner or detach the worker through this API.
    #[cfg(unix)]
    pub(crate) fn start_socket_read(&mut self, handle: &TenantHandle, operation: u64,
        socket: std::os::unix::net::UnixStream) -> Result<(), Failure>
    {
        use std::io::Read;
        // Authenticate first; all admission and polling are serialized by
        // &mut self. Count unjoined workers, not merely running threads.
        // No hidden queue or reservation on capacity rejection.
        self.checked_mut(handle)?;
        const MAX_SOCKET_WORKERS: usize = 2;
        if self.tenants.values().filter(|t| t.pending_read.is_some()).count() >= MAX_SOCKET_WORKERS {
            return Err("socket worker capacity exhausted".into());
        }
        let tenant = self.checked_mut(handle)?;
        if tenant.phase != Phase::Running || tenant.pending_read.is_some() {
            return Err("socket read admission closed or busy".into());
        }
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
        let cancel = socket.try_clone()?;
        let receipt = tenant.completions.register(operation)?;
        match std::thread::Builder::new().spawn(move || {
            let mut socket = socket;
            let mut bytes = [0u8; 4];
            socket.read_exact(&mut bytes)?;
            Ok(bytes)
        }) {
            Ok(worker) => {
                tenant.pending_read = Some(PendingRead { cancel, receipt, worker });
                Ok(())
            }
            Err(error) => {
                // Builder::spawn returned no JoinHandle and started no worker.
                // Its owned closure has been dropped; rollback is safe.
                tenant.completions.complete(&receipt)?;
                Err(error.into())
            }
        }
    }

    /// Request cancellation of an admitted read. Shutdown only interrupts
    /// socket I/O; it does not consume a receipt or release a worker slot.
    /// A racing successful read remains a valid result. The caller must poll
    /// and join the worker regardless of this request's outcome.
    #[cfg(unix)]
    pub(crate) fn request_socket_cancel(&mut self, handle: &TenantHandle) -> Result<(), Failure> {
        let tenant = self.checked_mut(handle)?;
        let pending = tenant.pending_read.as_ref().ok_or("no admitted socket read")?;
        pending.cancel.shutdown(std::net::Shutdown::Read)?;
        Ok(())
    }

    /// None means no completed read to deliver yet, never a physical ack.
    /// A joined error (including EOF) is a terminal result, not a live owner.
    /// Is-finished avoids waiting for ongoing I/O; join may still briefly wait
    /// for OS thread teardown. This is not a hard-real-time scheduler path.
    #[cfg(unix)]
    pub(crate) fn poll_socket_read(&mut self, handle: &TenantHandle)
        -> Result<Option<std::io::Result<[u8; 4]>>, Failure>
    {
        let tenant = self.checked_mut(handle)?;
        if !tenant.pending_read.as_ref().is_some_and(|p| p.worker.is_finished()) {
            return Ok(None);
        }
        let PendingRead { cancel, receipt, worker } = tenant.pending_read.take().expect("checked pending read");
        let outcome = worker.join().unwrap_or_else(|_| Err(std::io::Error::other("socket worker panicked")));
        // Only after join returns can the ledger release physical ownership.
        // An unexpected ledger mismatch retains remaining debt, never invents
        // a successful receipt or permits a live worker to escape.
        drop(cancel);
        tenant.completions.complete(&receipt)?;
        Ok(Some(outcome))
    }

    /// Permanently close registry-wide admission and all existing tenants.
    /// Idempotent; does not erase accepted work or release external owners.
    /// Broker must retain this registry and complete all obligations before drop.
    pub(crate) fn begin_registry_shutdown(&mut self) {
        self.accepting = false;
        for tenant in self.tenants.values_mut() {
            tenant.durable.quiesce();
            tenant.phase = Phase::Quiescing;
        }
    }

    /// Close admission, retire only debt-free tenants, and report how many
    /// remain. This retryable shutdown step never waits for external debt.
    /// Destruction of idle Stores itself is not a hard-real-time operation. The caller
    /// retains ownership and must continue serving trusted completions.
    /// No timeout or logical failure can substitute for physical completion.
    pub(crate) fn poll_registry_shutdown(&mut self) -> usize {
        self.begin_registry_shutdown();
        self.tenants.retain(|_, tenant|
            !tenant.ownership_drained());
        self.tenants.len()
    }

    pub(crate) fn registry_drained(&self) -> bool {
        !self.accepting && self.tenants.is_empty()
    }

    pub fn begin_shutdown(&mut self, handle: &TenantHandle) -> Result<(), Failure> {
        let tenant = self.checked_mut(handle)?;
        if tenant.phase != Phase::Running {
            return Err("tenant already quiescing".into());
        }
        tenant.durable.quiesce();
        tenant.phase = Phase::Quiescing;
        Ok(())
    }

    pub fn destroy(&mut self, handle: &TenantHandle) -> Result<(), Failure> {
        let tenant = self.checked_mut(handle)?;
        if tenant.phase != Phase::Quiescing {
            return Err("tenant must quiesce before destruction".into());
        }
        if !tenant.ownership_drained() {
            return Err("tenant has unretired queue work or external completion owners".into());
        }
        // This registry is synchronously borrowed via &mut self: destruction
        // cannot overlap an invoke through its safe Rust API. Production
        // brokers must serialize/await outstanding requests before calling it.
        self.tenants.remove(&handle.id);
        Ok(())
    }

    // Debug smoke only: real Store lifecycle with BOTH ownership ledgers
    // populated. Exercise shutdown and actual guest fuel traps, draining
    // in either order. No concurrency or physical I/O authorization.
    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub(crate) fn verify_dual_obligation_lifecycle(&mut self, fuel: u64) -> Result<(), Failure> {
        use crate::durable_lock_queues::ActorKey;
        let mut histories = 0;
        for round in 0..16u64 {
            for fault in [false, true] {
                for receipt_first in [false, true] {
                    assert_eq!(self.active_tenants(), 0);
                    let owner = self.admit("dual-owner")?;
                    let peer = self.admit("dual-peer")?;
                    let operation = round + 1;
                    let actor = ActorKey::host_issued(1, operation)?;
                    let receipt = self.register_external(&owner, operation)?;
                    let foreign = self.register_external(&peer, operation)?;
                    let (ticket, head) = self.checked_mut(&owner)?.durable.enqueue(actor, 1, operation, 8)?;
                    assert!(head);
                    assert!(self.checked_mut(&owner)?.durable.claim(ticket)?);
                    assert_eq!(self.invoke(&owner, fuel)?, 1);
                    assert_eq!(self.invoke(&peer, fuel)?, 1);
                    if fault {
                        assert_eq!(self.invoke(&owner, fuel)?, 2);
                        let err = self.invoke(&owner, fuel).expect_err("expected real fuel trap");
                        let mut cause: Option<&(dyn Error + 'static)> = Some(err.as_ref());
                        let mut fuel_trap = false;
                        while let Some(e) = cause {
                            let msg = e.to_string().to_ascii_lowercase();
                            fuel_trap |= msg.contains("all fuel consumed") || msg.contains("out of fuel");
                            cause = e.source();
                        }
                        assert!(fuel_trap, "wrong failure: {err}");
                    } else {
                        self.begin_shutdown(&owner)?;
                    }
                    assert_eq!(self.active_tenants(), 2);
                    assert!(self.destroy(&owner).is_err());
                    assert!(self.admit("dual-owner").is_err());
                    assert!(self.admit("extra").is_err());
                    assert!(self.invoke(&owner, fuel).is_err());
                    assert!(self.register_external(&owner, operation + 100).is_err());
                    assert!(self.checked_mut(&owner)?.durable.enqueue(actor, 2, operation + 100, 8).is_err());
                    assert!(self.complete_external(&owner, &foreign).is_err());
                    let snap = self.checked_mut(&owner)?.durable.snapshot();
                    assert_eq!((snap.entries, snap.bytes, snap.locks, snap.running_actors, snap.accepting), (1, 8, 1, 1, false));
                    if receipt_first {
                        self.complete_external(&owner, &receipt)?;
                        assert!(self.complete_external(&owner, &receipt).is_err());
                        assert!(self.destroy(&owner).is_err());
                        assert_eq!(self.checked_mut(&owner)?.durable.finish(ticket)?, None);
                    } else {
                        assert_eq!(self.checked_mut(&owner)?.durable.finish(ticket)?, None);
                        assert!(self.checked_mut(&owner)?.durable.drained());
                        assert!(self.destroy(&owner).is_err());
                        self.complete_external(&owner, &receipt)?;
                        assert!(self.complete_external(&owner, &receipt).is_err());
                    }
                    assert_eq!(self.active_tenants(), 2);
                    assert!(self.checked_mut(&owner)?.durable.drained());
                    self.destroy(&owner)?;
                    assert_eq!(self.active_tenants(), 1);
                    let fresh = self.admit("dual-owner")?;
                    let fresh_receipt = self.register_external(&fresh, operation)?;
                    let (fresh_ticket, _) = self.checked_mut(&fresh)?.durable.enqueue(actor, 1, operation, 8)?;
                    assert!(self.complete_external(&fresh, &receipt).is_err());
                    assert!(self.complete_external(&owner, &fresh_receipt).is_err());
                    assert!(self.checked_mut(&fresh)?.durable.claim(ticket).is_err());
                    assert!(self.checked_mut(&fresh)?.durable.claim(fresh_ticket)?);
                    assert_eq!(self.invoke(&fresh, fuel)?, 1);
                    assert_eq!(self.invoke(&peer, fuel)?, 2);
                    self.begin_shutdown(&fresh)?;
                    self.complete_external(&fresh, &fresh_receipt)?;
                    assert!(self.destroy(&fresh).is_err());
                    self.checked_mut(&fresh)?.durable.finish(fresh_ticket)?;
                    self.destroy(&fresh)?;
                    self.begin_shutdown(&peer)?;
                    self.complete_external(&peer, &foreign)?;
                    self.destroy(&peer)?;
                    assert_eq!(self.active_tenants(), 0);
                    histories += 1;
                }
            }
        }
        assert_eq!(histories, 64);
        eprintln!("TENANT_DUAL_OBLIGATION_PASS histories=64 guest_faults=32 drain_orders=2");
        Ok(())
    }


    // Exercise actual Store retirement under racing broker requests. The
    // registry's &mut API requires serialized access; this test uses a mutex,
    // not a new concurrent production API or a physical I/O completion oracle.
    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub(crate) fn verify_broker_retirement_races(&mut self, fuel: u64) -> Result<(), Failure> {
        use crate::durable_lock_queues::ActorKey;
        use std::sync::{Barrier, Mutex};
        use std::thread;
        let mut transitions = 0usize;
        for round in 0..128u64 {
            assert_eq!(self.active_tenants(), 0);
            let owner = self.admit("race-owner")?;
            let peer = self.admit("race-peer")?;
            let receipt = self.register_external(&owner, 1)?;
            let peer_receipt = self.register_external(&peer, 1)?;
            let actor = ActorKey::host_issued(1, round + 1)?;
            let (ticket, _) = self.checked_mut(&owner)?.durable.enqueue(actor, 1, 1, 8)?;
            assert!(self.checked_mut(&owner)?.durable.claim(ticket)?);
            self.begin_shutdown(&owner)?;
            let state = Mutex::new((&mut *self, Vec::<(usize, bool)>::new()));
            let start = Barrier::new(4);
            thread::scope(|scope| {
                for action in 0..4 {
                    let state = &state;
                    let start = &start;
                    let owner = &owner;
                    let receipt = &receipt;
                    scope.spawn(move || {
                        start.wait();
                        let mut guard = state.lock().unwrap();
                        let registry = &mut *guard.0;
                        let ok = match action {
                            0 | 1 => registry.complete_external(owner, receipt).is_ok(),
                            2 => registry.checked_mut(owner).and_then(|t| {
                                t.durable.finish(ticket)?;
                                Ok(())
                            }).is_ok(),
                            3 => registry.destroy(owner).is_ok(),
                            _ => unreachable!(),
                        };
                        guard.1.push((action, ok));
                    });
                }
            });
            let (_, history) = state.into_inner().unwrap();
            assert_eq!(history.len(), 4);
            // Independent sequential oracle checks the observed linearization
            // order. Duplicate completion must never consume another owner.
            let (mut pending, mut queued, mut live) = (true, true, true);
            let mut seen = [false; 4];
            for (action, observed) in history {
                assert!(!seen[action]);
                seen[action] = true;
                let expected = match action {
                    0 | 1 => {
                        let ok = live && pending;
                        if ok { pending = false; }
                        ok
                    }
                    2 => {
                        let ok = live && queued;
                        if ok { queued = false; }
                        ok
                    }
                    3 => {
                        let ok = live && !pending && !queued;
                        if ok { live = false; }
                        ok
                    }
                    _ => unreachable!(),
                };
                assert_eq!(observed, expected, "round {round} action {action}");
                transitions += 1;
            }
            assert!(seen.iter().all(|x| *x));
            assert!(!pending && !queued);
            assert_eq!(self.active_tenants(), if live { 2 } else { 1 });
            if live { self.destroy(&owner)?; }
            let fresh = self.admit("race-owner")?;
            let fresh_receipt = self.register_external(&fresh, 1)?;
            assert!(self.complete_external(&fresh, &receipt).is_err());
            assert!(self.complete_external(&owner, &fresh_receipt).is_err());
            assert!(self.complete_external(&peer, &receipt).is_err());
            assert_eq!(self.invoke(&peer, fuel)?, 1);
            self.begin_shutdown(&fresh)?;
            assert!(self.destroy(&fresh).is_err());
            self.complete_external(&fresh, &fresh_receipt)?;
            self.destroy(&fresh)?;
            self.begin_shutdown(&peer)?;
            assert!(self.destroy(&peer).is_err());
            self.complete_external(&peer, &peer_receipt)?;
            self.destroy(&peer)?;
            assert_eq!(self.active_tenants(), 0);
        }
        assert_eq!(transitions, 512);
        eprintln!("TENANT_BROKER_RETIREMENT_PASS histories=128 transitions=512");
        Ok(())
    }

    // Real guest-backed shutdown with one already-quiescing tenant, a claimed
    // queue entry, and independently outstanding external completion owners.
    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub(crate) fn verify_registry_shutdown(&mut self, fuel: u64) -> Result<(), Failure> {
        use crate::durable_lock_queues::ActorKey;
        assert_eq!(self.active_tenants(), 0);
        assert!(!self.registry_drained());
        let a = self.admit("close-a")?;
        let b = self.admit("close-b")?;
        let ra = self.register_external(&a, 1)?;
        let rb = self.register_external(&b, 1)?;
        let actor = ActorKey::host_issued(1, 1)?;
        let (ticket, _) = self.checked_mut(&a)?.durable.enqueue(actor, 1, 1, 1)?;
        assert!(self.checked_mut(&a)?.durable.claim(ticket)?);
        assert_eq!(self.invoke(&a, fuel)?, 1);
        assert_eq!(self.invoke(&b, fuel)?, 1);
        self.begin_shutdown(&a)?;
        self.begin_registry_shutdown();
        self.begin_registry_shutdown();
        assert!(!self.registry_drained());
        assert_eq!(self.active_tenants(), 2);
        for handle in [&a, &b] {
            assert!(self.invoke(handle, fuel).is_err());
            assert!(self.register_external(handle, 2).is_err());
            assert!(self.checked_mut(handle)?.durable.enqueue(actor, 2, 2, 1).is_err());
            assert!(self.destroy(handle).is_err());
        }
        assert!(self.admit("new").is_err());
        assert!(self.admit_tenant_vm("new").is_err());
        assert!(self.complete_external(&a, &rb).is_err());
        self.complete_external(&b, &rb)?;
        self.destroy(&b)?;
        assert!(!self.registry_drained());
        assert_eq!(self.active_tenants(), 1);
        // With an actual free slot, admission must still be denied.
        assert!(self.admit("close-b").is_err());
        assert!(self.admit("new").is_err());
        self.complete_external(&a, &ra)?;
        assert!(self.destroy(&a).is_err());
        self.checked_mut(&a)?.durable.finish(ticket)?;
        self.destroy(&a)?;
        assert!(self.registry_drained());
        assert_eq!(self.active_tenants(), 0);
        assert!(self.admit("close-a").is_err());
        assert!(self.admit("new").is_err());
        assert!(self.complete_external(&a, &ra).is_err());
        self.begin_registry_shutdown();
        assert!(self.registry_drained());
        eprintln!("TENANT_REGISTRY_SHUTDOWN_PASS closed_admission=1 dual_drain=1");
        Ok(())
    }

    // Guest-backed recovery path: poll must preserve both kinds of debt,
    // retire idle tenants independently, and never reopen admission.
    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub(crate) fn verify_shutdown_poll(&mut self, fuel: u64) -> Result<(), Failure> {
        use crate::durable_lock_queues::ActorKey;
        assert_eq!(self.active_tenants(), 0);
        let a = self.admit("poll-owner")?;
        let b = self.admit("poll-idle")?;
        let receipt = self.register_external(&a, 1)?;
        let actor = ActorKey::host_issued(1, 1)?;
        let (head, _) = self.checked_mut(&a)?.durable.enqueue(actor, 1, 1, 1)?;
        let (waiter, _) = self.checked_mut(&a)?.durable.enqueue(actor, 1, 2, 1)?;
        assert!(self.checked_mut(&a)?.durable.claim(head)?);
        assert_eq!(self.invoke(&a, fuel)?, 1);
        assert_eq!(self.invoke(&b, fuel)?, 1);
        assert_eq!(self.poll_registry_shutdown(), 1);
        assert_eq!(self.poll_registry_shutdown(), 1);
        assert!(self.checked_mut(&b).is_err());
        assert!(!self.registry_drained());
        assert!(self.admit("poll-idle").is_err());
        assert!(self.register_external(&a, 2).is_err());
        assert!(self.invoke(&a, fuel).is_err());
        let before = self.checked_mut(&a)?.durable.snapshot();
        assert_eq!(self.poll_registry_shutdown(), 1);
        assert_eq!(self.checked_mut(&a)?.durable.snapshot(), before);
        self.checked_mut(&a)?.durable.cancel_waiter(waiter)?;
        assert_eq!(self.poll_registry_shutdown(), 1);
        self.checked_mut(&a)?.durable.finish(head)?;
        assert_eq!(self.poll_registry_shutdown(), 1);
        self.complete_external(&a, &receipt)?;
        assert_eq!(self.poll_registry_shutdown(), 0);
        assert!(self.registry_drained());
        assert_eq!(self.poll_registry_shutdown(), 0);
        assert!(self.complete_external(&a, &receipt).is_err());
        assert!(self.admit("poll-owner").is_err());
        eprintln!("TENANT_REGISTRY_POLL_PASS idle_retired=1 debt_preserved=1");
        Ok(())
    }

    // This is an actual host-side asynchronous physical operation, not a
    // guest import or a production broker. The scoped worker owns its socket
    // and buffer; the Store never crosses the thread boundary. Only successful
    // join plus result validation authorizes trusted settlement.
    #[cfg(all(unix, oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub(crate) fn verify_physical_completion_poll(&mut self, fuel: u64) -> Result<(), Failure> {
        use std::io::{Read, Write};
        use std::os::unix::net::UnixStream;
        use std::sync::mpsc;
        use std::time::Duration;
        let owner = self.admit("physical-owner")?;
        let idle = self.admit("physical-idle")?;
        assert_eq!(self.invoke(&owner, fuel)?, 1);
        assert_eq!(self.invoke(&idle, fuel)?, 1);
        let (mut reader, mut writer) = UnixStream::pair()?;
        reader.set_read_timeout(Some(Duration::from_secs(10)))?;
        writer.set_write_timeout(Some(Duration::from_secs(10)))?;
        // Register before launching external work; no work starts if
        // admission is denied. The physical operation owns only host bytes.
        let receipt = self.register_external(&owner, 1)?;
        std::thread::scope(|scope| -> Result<(), Failure> {
            let (started_tx, started_rx) = mpsc::sync_channel(1);
            let (done_tx, done_rx) = mpsc::sync_channel(1);
            let worker = scope.spawn(move || -> std::io::Result<[u8; 4]> {
                let mut bytes = [0u8; 4];
                started_tx.send(()).map_err(|_| std::io::Error::other("start receiver closed"))?;
                reader.read_exact(&mut bytes)?;
                done_tx.send(()).map_err(|_| std::io::Error::other("completion receiver closed"))?;
                Ok(bytes)
            });
            started_rx.recv_timeout(Duration::from_secs(5))?;
            // No bytes sent: operation cannot have succeeded. Logical close,
            // a dropped handle or a poll is not a physical completion.
            assert_eq!(self.poll_registry_shutdown(), 1);
            assert!(self.checked_mut(&idle).is_err());
            assert!(self.destroy(&owner).is_err());
            assert!(self.register_external(&owner, 2).is_err());
            assert!(matches!(done_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
            assert_eq!(self.poll_registry_shutdown(), 1);
            writer.write_all(b"atto")?;
            done_rx.recv_timeout(Duration::from_secs(5))?;
            let bytes = worker.join().map_err(|_| "physical worker panicked")??;
            assert_eq!(&bytes, b"atto");
            // Only the trusted host settles the receipt, after the worker
            // has exited, so its buffer and socket are no longer live.
            self.complete_external(&owner, &receipt)?;
            assert_eq!(self.poll_registry_shutdown(), 0);
            assert!(self.registry_drained());
            assert!(self.complete_external(&owner, &receipt).is_err());
            Ok(())
        })?;
        eprintln!("TENANT_PHYSICAL_COMPLETION_PASS socket_read=1 joined=1");
        Ok(())
    }

    // Actual bounded broker exercises success, EOF, duplicate admission and
    // permanent shutdown. EOF is a real terminal failure, not cancellation.
    #[cfg(all(unix, oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub(crate) fn verify_socket_broker(&mut self, fuel: u64) -> Result<(), Failure> {
        use std::io::Write;
        use std::os::unix::net::UnixStream;
        use std::time::{Duration, Instant};
        let a = self.admit("broker-success")?;
        let b = self.admit("broker-eof")?;
        assert_eq!(self.invoke(&a, fuel)?, 1);
        assert_eq!(self.invoke(&b, fuel)?, 1);
        let (ra, mut wa) = UnixStream::pair()?;
        let (rb, wb) = UnixStream::pair()?;
        self.start_socket_read(&a, 1, ra)?;
        self.start_socket_read(&b, 1, rb)?;
        let (duplicate, _peer) = UnixStream::pair()?;
        assert!(self.start_socket_read(&a, 2, duplicate).is_err());
        assert!(self.poll_socket_read(&a)?.is_none());
        assert!(self.poll_socket_read(&b)?.is_none());
        assert_eq!(self.poll_registry_shutdown(), 2);
        assert!(self.destroy(&a).is_err());
        assert!(self.destroy(&b).is_err());
        let (late, _peer) = UnixStream::pair()?;
        assert!(self.start_socket_read(&a, 3, late).is_err());
        wa.write_all(b"atto")?;
        drop(wb);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut finished = 0;
        for (handle, success) in [(&a, true), (&b, false)] {
            let result = loop {
                if let Some(result) = self.poll_socket_read(handle)? { break result; }
                if Instant::now() >= deadline { return Err("socket broker did not terminate".into()); }
                std::thread::sleep(Duration::from_millis(1));
            };
            if success { assert_eq!(result?, *b"atto"); }
            else { assert_eq!(result.expect_err("EOF must fail").kind(), std::io::ErrorKind::UnexpectedEof); }
            assert!(self.poll_socket_read(handle)?.is_none());
            finished += 1;
        }
        assert_eq!(finished, 2);
        assert_eq!(self.poll_registry_shutdown(), 0);
        assert!(self.registry_drained());
        assert!(self.poll_socket_read(&a).is_err());
        eprintln!("TENANT_SOCKET_BROKER_PASS success=1 eof=1 joined=2");
        Ok(())
    }

    // Actual cancellation/capacity regression. A cancelled but unjoined
    // worker occupies capacity, even if the OS read has already returned.
    #[cfg(all(unix, oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub(crate) fn verify_socket_cancel_budget(&mut self, fuel: u64) -> Result<(), Failure> {
        use std::io::Write;
        use std::os::unix::net::UnixStream;
        use std::time::{Duration, Instant};
        let a = self.admit("cancel-a")?;
        let b = self.admit("cancel-b")?;
        let c = self.admit("cancel-c")?;
        for handle in [&a, &b, &c] { assert_eq!(self.invoke(handle, fuel)?, 1); }
        let (ra, _wa) = UnixStream::pair()?;
        let (rb, mut wb) = UnixStream::pair()?;
        self.start_socket_read(&a, 1, ra)?;
        self.start_socket_read(&b, 1, rb)?;
        let (rc, _wc) = UnixStream::pair()?;
        assert!(self.start_socket_read(&c, 1, rc).is_err());
        assert!(self.checked_mut(&c)?.ownership_drained());
        self.request_socket_cancel(&a)?;
        // No join yet, even after logical cancellation.
        let (rc, _wc) = UnixStream::pair()?;
        assert!(self.start_socket_read(&c, 1, rc).is_err());
        assert!(self.checked_mut(&c)?.ownership_drained());
        self.begin_shutdown(&a)?;
        assert!(self.destroy(&a).is_err());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(result) = self.poll_socket_read(&a)? {
                assert_eq!(result.expect_err("cancelled read").kind(), std::io::ErrorKind::UnexpectedEof);
                break;
            }
            if Instant::now() >= deadline { return Err("cancelled read did not terminate".into()); }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(self.request_socket_cancel(&a).is_err());
        self.destroy(&a)?;
        let (rc, mut wc) = UnixStream::pair()?;
        self.start_socket_read(&c, 1, rc)?;
        // Complete the other reads. A late cancellation may race with an
        // already successful read; either physical terminal result is safe.
        wb.write_all(b"atto")?;
        wc.write_all(b"atto")?;
        self.request_socket_cancel(&c)?;
        assert_eq!(self.poll_registry_shutdown(), 2);
        for (handle, must_succeed) in [(&b, true), (&c, false)] {
            loop {
                if let Some(result) = self.poll_socket_read(handle)? {
                    match result {
                        Ok(bytes) => assert_eq!(bytes, *b"atto"),
                        Err(error) => {
                            assert!(!must_succeed);
                            assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
                        }
                    }
                    break;
                }
                if Instant::now() >= deadline { return Err("socket read did not terminate".into()); }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert_eq!(self.poll_registry_shutdown(), 0);
        assert!(self.registry_drained());
        eprintln!("TENANT_SOCKET_CANCEL_BUDGET_PASS joined=3 capacity=2");
        Ok(())
    }

    // Debug-only subprocess fixture. The ordinary return path must be
    // unreachable when either ownership ledger still has debt.
    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub(crate) fn prepare_drop_smoke(&mut self, mode: &str, fuel: u64) -> Result<(), Failure> {
        use crate::durable_lock_queues::ActorKey;
        let owner = self.admit("drop-owner")?;
        if self.invoke(&owner, fuel)? != 1 {
            return Err("drop fixture requires counter guest".into());
        }
        let actor = ActorKey::host_issued(1, 1)?;
        match mode {
            "receipt" => {
                let _receipt = self.register_external(&owner, 1)?;
                // A dropped receipt cannot silently settle its registered debt.
            }
            "claimed" => {
                let (ticket, _) = self.checked_mut(&owner)?.durable.enqueue(actor, 1, 1, 1)?;
                assert!(self.checked_mut(&owner)?.durable.claim(ticket)?);
            }
            "waiting" => {
                let _ticket = self.checked_mut(&owner)?.durable.enqueue(actor, 1, 1, 1)?;
            }
            "drained" => {
                let receipt = self.register_external(&owner, 1)?;
                let (ticket, _) = self.checked_mut(&owner)?.durable.enqueue(actor, 1, 1, 1)?;
                assert!(self.checked_mut(&owner)?.durable.claim(ticket)?);
                self.begin_registry_shutdown();
                self.complete_external(&owner, &receipt)?;
                self.checked_mut(&owner)?.durable.finish(ticket)?;
                self.destroy(&owner)?;
                assert!(self.registry_drained());
            }
            "empty-ledgers" => { /* a live but idle Store is safe to drop */ }
            _ => return Err("unknown drop smoke mode".into()),
        }
        Ok(())
    }

    // Debug-only real guest regression. The trusted host queues are exercised
    // directly; this does not expose them to guest code or prove external I/O.
    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    pub(crate) fn verify_fault_retains_durable_debt(&mut self, fuel: u64) -> Result<(), Failure> {
        self.verify_fault_debt_case(fuel, None)?;
        self.verify_fault_debt_case(fuel, Some(true))?;
        self.verify_fault_debt_case(fuel, Some(false))
    }

    #[cfg(all(oreslang_debug_cargo_profile, debug_assertions, feature = "insecure-dev-caller-pin"))]
    fn verify_fault_debt_case(&mut self, fuel: u64, external_first: Option<bool>) -> Result<(), Failure> {
        let handle = self.admit("retained-debt")?;
        let peer = self.admit("debt-peer")?;
        let receipt = if external_first.is_some() { Some(self.register_external(&handle, 1)?) } else { None };
        let actor = ActorKey::host_issued(1, 1)?;
        let waiter = ActorKey::host_issued(2, 1)?;
        let (running, waiting) = {
            let queue = &mut self.checked_mut(&handle)?.durable;
            let (running, _) = queue.enqueue(actor, 1, 1, 16)?;
            let (waiting, _) = queue.enqueue(waiter, 1, 2, 32)?;
            if !queue.claim(running)? {
                return Err("running queue fixture was not claimed".into());
            }
            (running, waiting)
        };
        if self.invoke(&handle, fuel)? != 1 || self.invoke(&handle, fuel)? != 2
            || self.invoke(&peer, fuel)? != 1 {
            return Err("durable debt guest fixture did not initialize".into());
        }
        let error = self.invoke(&handle, fuel).expect_err("third guest invocation must trap");
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error.as_ref());
        let mut exhausted = false;
        while let Some(err) = cause {
            let message = err.to_string().to_ascii_lowercase();
            if message.contains("all fuel consumed") || message.contains("out of fuel") {
                exhausted = true;
                break;
            }
            cause = err.source();
        }
        if !exhausted || self.active_tenants() != 2
            || self.admit("retained-debt").is_ok() || self.admit("extra").is_ok()
            || self.invoke(&handle, fuel).is_ok() || self.destroy(&handle).is_ok()
            || self.begin_shutdown(&handle).is_ok() {
            return Err("fault failed to retain and fence durable debt".into());
        }
        if self.register_external(&handle, 2).is_ok() {
            return Err("fault reopened external admission".into());
        }
        if external_first == Some(true) {
            let r = receipt.as_ref().expect("dual-debt fixture");
            self.complete_external(&handle, r)?;
            if self.complete_external(&handle, r).is_ok() || self.destroy(&handle).is_ok() {
                return Err("external-first settlement released live queue ownership".into());
            }
        }
        {
            let queue = &mut self.checked_mut(&handle)?.durable;
            let snapshot = queue.snapshot();
            if snapshot.accepting || snapshot.entries != 2 || snapshot.bytes != 48
                || snapshot.running_actors != 1
                || queue.enqueue(waiter, 2, 3, 1).is_ok()
                || queue.claim(waiting).is_ok() || queue.cancel_head(running).is_ok() {
                return Err("fault changed queue accounting or reopened admission".into());
            }
            if queue.finish(running)? != Some(waiting) || queue.finish(running).is_ok() {
                return Err("running work not settled exactly once".into());
            }
        }
        if self.destroy(&handle).is_ok() || self.invoke(&peer, fuel)? != 2 {
            return Err("partial settlement released Store or blocked peer".into());
        }
        {
            let queue = &mut self.checked_mut(&handle)?.durable;
            if queue.cancel_head(waiting)?.is_some() || !queue.drained() {
                return Err("trusted queue cleanup did not drain".into());
            }
        }
        if external_first == Some(false) {
            if self.destroy(&handle).is_ok() {
                return Err("queue-first settlement released live external ownership".into());
            }
            let r = receipt.as_ref().expect("dual-debt fixture");
            self.complete_external(&handle, r)?;
            if self.complete_external(&handle, r).is_ok() {
                return Err("duplicate external settlement accepted".into());
            }
        }
        self.destroy(&handle)?;
        let fresh = self.admit("retained-debt")?;
        {
            let queue = &mut self.checked_mut(&fresh)?.durable;
            let (current, _) = queue.enqueue(actor, 1, 1, 16)?;
            if queue.claim(running).is_ok() || queue.finish(running).is_ok()
                || queue.cancel_head(waiting).is_ok() || !queue.claim(current)? {
                return Err("stale queue ticket crossed generation".into());
            }
            queue.finish(current)?;
        }
        if let Some(r) = receipt.as_ref() {
            if self.complete_external(&fresh, r).is_ok() {
                return Err("stale external receipt crossed tenant generation".into());
            }
        }
        if self.invoke(&handle, fuel).is_ok() || self.invoke(&fresh, fuel)? != 1 {
            return Err("old tenant handle crossed generation".into());
        }
        self.begin_shutdown(&fresh)?;
        self.destroy(&fresh)?;
        self.begin_shutdown(&peer)?;
        self.destroy(&peer)?;
        if self.active_tenants() != 0 {
            return Err("durable debt fault smoke leaked Stores".into());
        }
        Ok(())
    }

    pub fn active_tenants(&self) -> usize {
        self.tenants.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_vm_alias_preserves_host_admission_signature() {
        let _admit: fn(&mut TenantRegistry, &str) -> Result<TenantVMHandle, Failure> =
            TenantRegistry::admit_tenant_vm;
        // Type/signature check only; this is not untrusted guest execution.
    }

    #[test]
    fn tenant_ids_are_ascii_bounded_and_never_paths() {
        assert!(valid_tenant_id("customer-1.scope_2"));
        for candidate in ["", ".", "..", "../x", "foo/bar", "a b", "a\n", "é"] {
            assert!(!valid_tenant_id(candidate), "{candidate:?}");
        }
        assert!(!valid_tenant_id(&"a".repeat(129)));
        assert!(valid_tenant_id(&"a".repeat(128)));
        // Keep the exact same host-identity grammar as Java, LLVM,
        // Cranelift and Native AOT. Never consume tenant slots on these.
        for candidate in ["tenant:other", "tenant\\other", "bad\\0name", "a%", "ténant"] {
            assert!(!valid_tenant_id(candidate), "{candidate:?}");
        }
    }

    #[test]
    fn denied_memory_growth_returns_a_trap_instead_of_a_guest_sentinel() {
        // Exercise Wasmtime's real StoreLimits policy; this is not a
        // substitute for executing a guest memory.grow in a native Store.
        let mut policy = StoreLimitsBuilder::new()
            .memory_size(GUEST_MEMORY_BYTES)
            .memories(1)
            .tables(0)
            .instances(1)
            .trap_on_grow_failure(true)
            .build();
        assert!(wasmtime::ResourceLimiter::memory_growing(
            &mut policy, GUEST_MEMORY_BYTES,
            GUEST_MEMORY_BYTES + 65536,
            Some(GUEST_MEMORY_BYTES),
        ).is_err(), "growth beyond tenant cap must fail by trap");
    }

    #[test]
    fn store_limit_denial_is_distinct_from_module_declared_maximum() {
        // Guest declares a two-page maximum and requests growth from one
        // to two pages. Only the host-imposed Store cap denies this request.
        let mut policy = StoreLimitsBuilder::new()
            .memory_size(GUEST_MEMORY_BYTES / 2)
            .trap_on_grow_failure(true)
            .build();
        let result = wasmtime::ResourceLimiter::memory_growing(
            &mut policy, GUEST_MEMORY_BYTES / 2,
            GUEST_MEMORY_BYTES, Some(GUEST_MEMORY_BYTES),
        );
        let error = result.expect_err("host quota must deny guest-permitted growth");
        assert!(error.to_string().contains("forcing trap when growing memory"));
    }

    #[test]
    fn scheduler_calls_cannot_refill_logical_fuel() {
        let mut remaining = 1_000;
        for _ in 0..10 {
            let granted = admitted_call_fuel(remaining, 128).unwrap();
            debit_used_fuel(&mut remaining, granted, granted - 100).unwrap();
        }
        assert_eq!(remaining, 0);
        assert!(admitted_call_fuel(remaining, 128).is_err());
        assert!(admitted_call_fuel(128, 0).is_err());
        assert!(admitted_call_fuel(128, MAX_FUEL + 1).is_err());
        let mut other_tenant = 256;
        let granted = admitted_call_fuel(other_tenant, 128).unwrap();
        debit_used_fuel(&mut other_tenant, granted, 64).unwrap();
        assert_eq!(other_tenant, 192);
        assert_eq!(admitted_call_fuel(other_tenant, 512).unwrap(), 192);
        assert!(debit_used_fuel(&mut other_tenant, 64, 65).is_err());
        assert_eq!(other_tenant, 192);
    }

    #[test]
    fn invalid_fuel_debits_are_atomic_and_never_forge_credit() {
        let mut remaining = 9_u64;
        for (grant, unused) in [(0, 0), (1, 2), (10, 0), (u64::MAX, 0)] {
            assert!(debit_used_fuel(&mut remaining, grant, unused).is_err());
            assert_eq!(remaining, 9, "invalid debit changed the tenant balance");
        }
        let granted = admitted_call_fuel(remaining, 100).unwrap();
        assert_eq!(granted, 9, "request cannot mint more than lifetime balance");
        debit_used_fuel(&mut remaining, granted, 8).unwrap();
        assert_eq!(remaining, 8);
        debit_used_fuel(&mut remaining, 8, 0).unwrap();
        assert_eq!(remaining, 0);
        assert!(admitted_call_fuel(remaining, 1).is_err());
    }

    #[test]
    fn resource_policy_is_bounded() {
        assert_eq!(MAX_TENANTS, 32);
        assert_eq!(GUEST_MEMORY_BYTES, 131072);
        assert!((1..=MAX_FUEL).contains(&1_000_000));
        assert!(!(1..=MAX_FUEL).contains(&0));
        // The real Wasmtime multi-Store proof lives in smoke.sh; constants
        // alone do not demonstrate memory separation or native execution.
    }

    #[test]
    fn tenant_id_unicode_scalar_refinement_against_independent_ascii_oracle() {
        fn oracle(id: &str) -> bool {
            !id.is_empty() && id.len() <= 128 && id != "." && id != ".." &&
                id.chars().all(|c| matches!(c as u32, 48..=57 | 65..=90 | 97..=122 | 45 | 46 | 95))
        }
        let mut cases = 0_u64;
        for n in 0..=0xffff {
            if let Some(c) = char::from_u32(n) {
                for id in [c.to_string(), format!("a{c}"), format!("{c}a")] {
                    assert_eq!(valid_tenant_id(&id), oracle(&id), "{id:?}");
                    cases += 1;
                }
            }
        }
        for n in 0..=130 {
            let id = "a".repeat(n);
            assert_eq!(valid_tenant_id(&id), oracle(&id));
            cases += 1;
        }
        for id in ["..", "...", ".a", "a.", "a..", "../a", "a/b", "a\\b", "a\n", "a\r", "a\u{2028}", "a\u{2029}", "😀"] {
            assert_eq!(valid_tenant_id(id), oracle(id));
            cases += 1;
        }
        assert_eq!(cases, (65536 - 2048) * 3 + 131 + 13);
        println!("native tenant ID scalar cases: {cases}");
    }
}
