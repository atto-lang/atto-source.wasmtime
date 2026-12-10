//! Trusted host-only durable scheduling queues inside a Wasmtime tenant Store.
//! Not a guest ABI, persistent message log, distributed lease, or OS sandbox.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

// Tenant generation is registry-local. A process-wide queue identity prevents
// otherwise identical tickets in separate registries from aliasing.
static NEXT_QUEUE: AtomicU64 = AtomicU64::new(1);
fn issue_queue_identity(counter: &AtomicU64) -> Result<u64, &'static str> {
    counter.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
        if current == 0 { None } else { current.checked_add(1) }
    }).map_err(|_| "queue identity exhausted")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ActorKey { id: u64, incarnation: u64 }
impl ActorKey {
    pub(crate) fn host_issued(id: u64, incarnation: u64) -> Result<Self, &'static str> {
        if id == 0 || incarnation == 0 { return Err("invalid actor identity"); }
        Ok(Self { id, incarnation })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ticket {
    queue_identity: u64, generation: u64, lock_id: u64, sequence: u64, operation_id: u64, actor: ActorKey,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) locks: usize, pub(crate) entries: usize,
    pub(crate) bytes: usize, pub(crate) running_actors: usize,
    pub(crate) accepting: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub(crate) max_locks: usize, pub(crate) max_entries: usize,
    pub(crate) max_per_lock: usize, pub(crate) max_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self { Self {max_locks: 1024, max_entries: 8192,
        max_per_lock: 128, max_bytes: 16 * 1024 * 1024} }
}
#[derive(Clone)]
struct Entry { ticket: Ticket, bytes: usize, claimed: bool }
pub(crate) struct DurableLockQueues {
    queue_identity: u64,
    generation: u64,
    limits: Limits,
    lanes: HashMap<u64, VecDeque<Entry>>,
    operations: HashSet<u64>,
    running: HashSet<ActorKey>,
    next_seq: u64,
    entries: usize,
    bytes: usize,
    accepting: bool,
}
impl DurableLockQueues {
    pub(crate) fn new(generation: u64, limits: Limits) -> Result<Self, &'static str> {
        if generation == 0 || limits.max_locks == 0 || limits.max_entries == 0 ||
           limits.max_per_lock == 0 || limits.max_bytes == 0 {
            return Err("invalid durable queue limits");
        }
        let queue_identity = issue_queue_identity(&NEXT_QUEUE)?;
        Ok(Self { queue_identity, generation, limits, lanes: HashMap::new(),
            operations: HashSet::new(), running: HashSet::new(),
            next_seq: 1, entries: 0, bytes: 0, accepting: true })
    }
    pub(crate) fn enqueue(&mut self, actor: ActorKey, lock_id: u64,
        operation_id: u64, bytes: usize) -> Result<(Ticket, bool), &'static str> {
        if lock_id == 0 || operation_id == 0 || bytes == 0 { return Err("invalid queue input"); }
        if !self.accepting { return Err("quiescing"); }
        if self.operations.contains(&operation_id) { return Err("duplicate pending operation"); }
        let existing = self.lanes.get(&lock_id);
        if self.entries >= self.limits.max_entries ||
           bytes > self.limits.max_bytes - self.bytes ||
           (existing.is_none() && self.lanes.len() >= self.limits.max_locks) ||
           existing.is_some_and(|lane| lane.len() >= self.limits.max_per_lock) {
            return Err("queue quota exceeded");
        }
        let next = self.next_seq.checked_add(1).ok_or("sequence exhausted")?;
        let ticket = Ticket {queue_identity:self.queue_identity,generation:self.generation,lock_id,
            sequence:self.next_seq,operation_id,actor};
        let lane = self.lanes.entry(lock_id).or_default();
        let head = lane.is_empty();
        lane.push_back(Entry {ticket, bytes, claimed:false});
        self.operations.insert(operation_id);
        self.next_seq = next;
        self.entries += 1;
        self.bytes += bytes;
        Ok((ticket,head))
    }
    fn head(&self, t: Ticket) -> Result<&Entry, &'static str> {
        if t.queue_identity != self.queue_identity || t.generation != self.generation { return Err("foreign ticket"); }
        let entry = self.lanes.get(&t.lock_id).and_then(|q|q.front())
            .ok_or("missing FIFO head")?;
        if entry.ticket != t { return Err("not FIFO head"); }
        Ok(entry)
    }
    pub(crate) fn claim(&mut self, t: Ticket) -> Result<bool, &'static str> {
        if !self.accepting { return Err("claims closed"); }
        if self.head(t)?.claimed { return Err("already claimed"); }
        if self.running.contains(&t.actor) { return Ok(false); }
        self.running.insert(t.actor);
        self.lanes.get_mut(&t.lock_id).ok_or("missing lane")?
            .front_mut().ok_or("missing head")?.claimed = true;
        Ok(true)
    }
    fn remove_head(&mut self, t: Ticket) -> Option<Ticket> {
        let lane = self.lanes.get_mut(&t.lock_id).expect("validated head");
        let popped = lane.pop_front().expect("validated entry");
        self.operations.remove(&popped.ticket.operation_id);
        self.entries -= 1;
        self.bytes -= popped.bytes;
        let next = lane.front().map(|entry|entry.ticket);
        if lane.is_empty() { self.lanes.remove(&t.lock_id); }
        next
    }
    pub(crate) fn finish(&mut self,t:Ticket)->Result<Option<Ticket>, &'static str>{
        if !self.head(t)?.claimed { return Err("unclaimed finish"); }
        if !self.running.remove(&t.actor) { return Err("not running"); }
        Ok(self.remove_head(t))
    }
    pub(crate) fn cancel_head(&mut self,t:Ticket)->Result<Option<Ticket>, &'static str>{
        if self.head(t)?.claimed { return Err("running head cannot cancel"); }
        Ok(self.remove_head(t))
    }
    pub(crate) fn cancel_waiter(&mut self,t:Ticket)->Result<(), &'static str>{
        if t.queue_identity != self.queue_identity || t.generation != self.generation { return Err("foreign ticket"); }
        let lane=self.lanes.get_mut(&t.lock_id).ok_or("unknown lane")?;
        let position=lane.iter().position(|entry|entry.ticket==t).ok_or("unknown ticket")?;
        if position==0 { return Err("head is not a waiter"); }
        let popped=lane.remove(position).ok_or("missing waiter")?;
        self.operations.remove(&popped.ticket.operation_id);
        self.entries-=1;
        self.bytes-=popped.bytes;
        Ok(())
    }
    pub(crate) fn has_actor(&self,actor:ActorKey)->bool {
        self.lanes.values().any(|lane|lane.iter().any(|entry|entry.ticket.actor==actor))
    }
    pub(crate) fn quiesce(&mut self) { self.accepting=false; }
    // An idle open queue owns no work but is not yet drained for retirement.
    pub(crate) fn ownership_empty(&self)->bool {
        self.entries==0 && self.bytes==0 &&
            self.running.is_empty() && self.lanes.is_empty() && self.operations.is_empty()
    }
    pub(crate) fn drained(&self)->bool {
        !self.accepting && self.ownership_empty()
    }
    /// Invocation failure seals further work. Only a fully drained queue
    /// permits automatic Store destruction. Claimed operations require an
    /// exact completion receipt; they cannot be silently discarded.
    pub(crate) fn seal_after_fault(&mut self) -> bool {
        self.quiesce();
        self.drained()
    }
    pub(crate) fn snapshot(&self)->Snapshot {
        Snapshot {locks:self.lanes.len(),entries:self.entries,bytes:self.bytes,
            running_actors:self.running.len(),accepting:self.accepting}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn actor(id:u64)->ActorKey { ActorKey::host_issued(id,1).unwrap() }
    #[test]
    fn fifo_actor_nonreentrancy_and_tenant_fencing() {
        let mut a=DurableLockQueues::new(11, Limits::default()).unwrap();
        let mut b=DurableLockQueues::new(12, Limits::default()).unwrap();
        let (t1,h1)=a.enqueue(actor(1),7,1,2).unwrap();
        let (t2,h2)=a.enqueue(actor(1),7,2,2).unwrap();
        let (t3,h3)=a.enqueue(actor(1),9,3,2).unwrap();
        let (foreign,_)=b.enqueue(actor(1),7,1,2).unwrap();
        assert!(h1 && !h2 && h3);
        assert!(a.claim(foreign).is_err());
        assert!(a.claim(t2).is_err());
        assert!(a.finish(t1).is_err());
        assert_eq!(a.claim(t1),Ok(true));
        assert_eq!(a.claim(t3),Ok(false));
        assert_eq!(a.finish(t1),Ok(Some(t2)));
        assert_eq!(a.claim(t3),Ok(true));
        assert_eq!(a.claim(t2),Ok(false));
        assert_eq!(a.finish(t3),Ok(None));
        assert_eq!(a.claim(t2),Ok(true));
        assert_eq!(a.finish(t2),Ok(None));
        assert!(a.claim(t1).is_err());
    }
    #[test]
    fn identical_numeric_tickets_in_separate_registries_do_not_alias() {
        for _ in 0..128 {
            let mut a=DurableLockQueues::new(1,Limits::default()).unwrap();
            let mut b=DurableLockQueues::new(1,Limits::default()).unwrap();
            let (a1,_)=a.enqueue(actor(1),7,1,2).unwrap();
            let (a2,_)=a.enqueue(actor(2),7,2,3).unwrap();
            let (b1,_)=b.enqueue(actor(1),7,1,2).unwrap();
            let (b2,_)=b.enqueue(actor(2),7,2,3).unwrap();
            assert_ne!(a1,b1); assert_ne!(a2,b2);
            let before=b.snapshot();
            assert!(b.claim(a1).is_err());
            assert!(b.cancel_head(a1).is_err());
            assert!(b.cancel_waiter(a2).is_err());
            assert_eq!(b.snapshot(),before);
            assert_eq!(b.claim(b1),Ok(true));
            let claimed=b.snapshot();
            assert!(b.finish(a1).is_err());
            assert_eq!(b.snapshot(),claimed);
            assert_eq!(b.finish(b1),Ok(Some(b2)));
            assert_eq!(b.cancel_head(b2),Ok(None));
            assert!(b.seal_after_fault());
            assert_eq!(a.snapshot().entries,2);
        }
    }
    #[test]
    fn ownership_empty_is_independent_of_admission() {
        let mut q=DurableLockQueues::new(1,Limits::default()).unwrap();
        assert!(q.ownership_empty());
        assert!(!q.drained());
        let (t,_)=q.enqueue(actor(1),1,1,1).unwrap();
        assert!(!q.ownership_empty());
        q.claim(t).unwrap();
        q.quiesce();
        assert!(!q.ownership_empty());
        assert!(!q.drained());
        q.finish(t).unwrap();
        assert!(q.ownership_empty());
        assert!(q.drained());
    }
    #[test]
    fn concurrent_issuer_exhaustion_is_linearizable() {
        use std::sync::Barrier;
        const WORKERS: usize = 16;
        const ATTEMPTS: usize = 16;
        for _ in 0..16 {
            let counter = AtomicU64::new(u64::MAX - 127);
            let start = Barrier::new(WORKERS);
            let mut all = std::thread::scope(|scope| {
                let jobs: Vec<_> = (0..WORKERS).map(|_| scope.spawn(|| {
                    start.wait();
                    (0..ATTEMPTS).map(|_| issue_queue_identity(&counter)).collect::<Vec<_>>()
                })).collect();
                jobs.into_iter().flat_map(|job| job.join().unwrap()).collect::<Vec<_>>()
            });
            assert_eq!(all.len(), WORKERS * ATTEMPTS);
            assert_eq!(all.iter().filter(|r| r.is_err()).count(), 129);
            let mut issued: Vec<u64> = all.drain(..).filter_map(Result::ok).collect();
            issued.sort_unstable();
            assert_eq!(issued, (u64::MAX - 127..u64::MAX).collect::<Vec<_>>());
            assert_eq!(counter.load(Ordering::Relaxed), u64::MAX);
            assert!(issue_queue_identity(&counter).is_err());
        }
        println!("QUEUE_ISSUER_RACE_PASS rounds=16 attempts=4096 issued=2032 denied=2064");
    }

    #[test]
    fn fault_drain_retains_waiters_and_claimed_charges() {
        for first in 1..=8 {
            for second in 1..=8 {
                let mut q = DurableLockQueues::new(1, Limits::default()).unwrap();
                let mut foreign = DurableLockQueues::new(1, Limits::default()).unwrap();
                let (a, _) = q.enqueue(actor(1), 7, 1, first).unwrap();
                let (b, _) = q.enqueue(actor(2), 7, 2, second).unwrap();
                let (fa, _) = foreign.enqueue(actor(1), 7, 1, first).unwrap();
                let (fb, _) = foreign.enqueue(actor(2), 7, 2, second).unwrap();
                assert_eq!(q.claim(a), Ok(true));
                assert!(!q.seal_after_fault());
                let before = q.snapshot();
                assert_eq!((before.entries, before.bytes, before.running_actors), (2, first + second, 1));
                assert!(q.finish(fa).is_err());
                assert!(q.cancel_waiter(fb).is_err());
                assert!(q.cancel_head(a).is_err());
                assert!(q.claim(b).is_err());
                assert_eq!(q.snapshot(), before);
                assert_eq!(q.finish(a), Ok(Some(b)));
                assert_eq!(q.snapshot().bytes, second);
                assert!(!q.drained());
                assert_eq!(q.cancel_head(b), Ok(None));
                assert!(q.drained());
                assert_eq!(q.snapshot().bytes, 0);
                assert_eq!(foreign.snapshot().bytes, first + second);
            }
        }
        println!("QUEUE_FAULT_DRAIN_PASS cases=64 foreign_denied=128");
    }

    #[test]
    fn issuer_exhaustion_is_permanent() {
        let counter=AtomicU64::new(u64::MAX-1);
        assert_eq!(issue_queue_identity(&counter),Ok(u64::MAX-1));
        for _ in 0..64 {
            assert!(issue_queue_identity(&counter).is_err());
            assert_eq!(counter.load(Ordering::Relaxed),u64::MAX);
        }
    }
    #[test]
    fn fault_seals_admission_but_retains_exact_cleanup_obligations() {
        let mut q=DurableLockQueues::new(1,Limits::default()).unwrap();
        let (a,_)=q.enqueue(actor(1),1,1,4).unwrap();
        let (b,_)=q.enqueue(actor(2),1,2,3).unwrap();
        assert_eq!(q.claim(a),Ok(true));
        assert!(!q.seal_after_fault());
        let held=q.snapshot();
        assert_eq!((held.entries,held.bytes,held.running_actors),(2,7,1));
        assert!(!held.accepting);
        assert!(q.enqueue(actor(3),2,3,1).is_err());
        assert!(q.claim(b).is_err());
        assert!(q.cancel_head(a).is_err());
        assert_eq!(q.snapshot(),held);
        assert_eq!(q.finish(a),Ok(Some(b)));
        assert!(!q.drained());
        assert_eq!(q.cancel_head(b),Ok(None));
        assert!(q.drained());
        assert!(q.seal_after_fault());
    }
    #[test]
    fn quotas_cancellation_shutdown_and_separate_actors() {
        let mut q=DurableLockQueues::new(2,Limits{
            max_locks:2,max_entries:3,max_per_lock:2,max_bytes:6}).unwrap();
        let (a,_)=q.enqueue(actor(1),1,1,4).unwrap();
        assert!(q.enqueue(actor(1),2,2,4).is_err());
        let (b,_)=q.enqueue(actor(2),2,2,1).unwrap();
        assert_eq!(q.claim(a),Ok(true));
        assert_eq!(q.claim(b),Ok(true));
        assert!(q.cancel_head(a).is_err());
        assert_eq!(q.snapshot().running_actors,2);
        assert_eq!(q.finish(a),Ok(None)); assert_eq!(q.finish(b),Ok(None));
        let (x,_)=q.enqueue(actor(1),1,5,1).unwrap();
        let (y,_)=q.enqueue(actor(1),1,6,1).unwrap();
        q.cancel_waiter(y).unwrap();
        q.quiesce();
        assert!(q.claim(x).is_err());
        assert_eq!(q.cancel_head(x),Ok(None));
        assert!(q.drained());
    }

    // Exhaust the reachable states of four pre-admitted tickets, two FIFO
    // lanes and two actors shared across lanes. No scheduler concurrency claim.
    #[test]
    fn finite_ticket_history_differential() {
        const LANES: [u64; 4] = [1, 1, 2, 2];
        const ACTORS: [u64; 4] = [1, 2, 1, 2];
        const BYTES: [usize; 4] = [1, 2, 4, 8];
        fn oracle(s: [u8; 5], action: usize) -> (i32, [u8; 5]) {
            let mut t = s;
            if action == 16 { t[0] = 0; return (1, t); }
            let i = action % 4;
            let op = action / 4;
            let status = s[i+1];
            let is_head = (0..4).find(|&j| LANES[j] == LANES[i] && s[j+1] != 2) == Some(i);
            if op == 0 {
                if s[0] == 0 || status != 0 || !is_head { return (-1, t); }
                if (0..4).any(|j| ACTORS[j] == ACTORS[i] && s[j+1] == 1) { return (0, t); }
                t[i+1] = 1;
                return (1, t);
            }
            if (op == 1 && (status != 1 || !is_head))
                || (op == 2 && (status != 0 || !is_head))
                || (op == 3 && (status != 0 || is_head)) { return (-1, t); }
            t[i+1] = 2;
            let next = (0..4).find(|&j| LANES[j] == LANES[i] && t[j+1] != 2);
            (if op == 3 { 1 } else { next.map_or(1, |j| j as i32 + 2) }, t)
        }
        fn apply(q: &mut DurableLockQueues, tickets: &[Ticket], action: usize) -> i32 {
            if action == 16 { q.quiesce(); return 1; }
            let t = tickets[action % 4];
            let encode = |v: Result<Option<Ticket>, &'static str>| match v {
                Err(_) => -1,
                Ok(None) => 1,
                Ok(Some(x)) => tickets.iter().position(|&y| y == x).expect("unknown ticket") as i32 + 2,
            };
            match action / 4 {
                0 => match q.claim(t) { Err(_) => -1, Ok(false) => 0, Ok(true) => 1 },
                1 => encode(q.finish(t)),
                2 => encode(q.cancel_head(t)),
                3 => if q.cancel_waiter(t).is_ok() { 1 } else { -1 },
                _ => unreachable!(),
            }
        }
        fn check(q: &DurableLockQueues, tickets: &[Ticket], s: [u8; 5]) {
            let snap = q.snapshot();
            assert_eq!(snap.accepting, s[0] == 1);
            assert_eq!(snap.entries, (0..4).filter(|&i| s[i+1] != 2).count());
            assert_eq!(snap.bytes, (0..4).filter(|&i| s[i+1] != 2).map(|i| BYTES[i]).sum::<usize>());
            assert_eq!(snap.running_actors, (0..4).filter(|&i| s[i+1] == 1).count());
            assert_eq!(q.drained(), s[0] == 0 && s[1..].iter().all(|&v| v == 2));
            for lane in [1, 2] {
                let expected: Vec<_> = (0..4).filter(|&i| LANES[i] == lane && s[i+1] != 2)
                    .map(|i| (tickets[i], s[i+1] == 1)).collect();
                let actual: Vec<_> = q.lanes.get(&lane).into_iter().flatten()
                    .map(|entry| (entry.ticket, entry.claimed)).collect();
                assert_eq!(actual, expected);
            }
            assert_eq!(q.operations.len(), snap.entries);
            for i in 0..4 {
                assert_eq!(q.operations.contains(&((i+1) as u64)), s[i+1] != 2);
            }
            for id in [1, 2] {
                assert_eq!(q.running.contains(&actor(id)),
                    (0..4).any(|i| ACTORS[i] == id && s[i+1] == 1));
            }
        }
        let initial = [1, 0, 0, 0, 0];
        let mut seen = HashSet::from([initial]);
        let mut pending = VecDeque::from([(initial, Vec::<usize>::new())]);
        let (mut edges, mut denied, mut blocked, mut accepted) = (0, 0, 0, 0);
        while let Some((state, history)) = pending.pop_front() {
            for action in 0..17 {
                let mut q = DurableLockQueues::new(1, Limits::default()).unwrap();
                let tickets: Vec<_> = (0..4).map(|i| q.enqueue(actor(ACTORS[i]),
                    LANES[i], (i+1) as u64, BYTES[i]).unwrap().0).collect();
                let mut prior = initial;
                for &h in &history {
                    let (want, after) = oracle(prior, h);
                    assert_eq!(apply(&mut q, &tickets, h), want);
                    prior = after;
                }
                assert_eq!(prior, state);
                check(&q, &tickets, state);
                let (want, after) = oracle(state, action);
                assert_eq!(apply(&mut q, &tickets, action), want);
                check(&q, &tickets, after);
                edges += 1;
                match want { -1 => denied += 1, 0 => blocked += 1, _ => accepted += 1 }
                if seen.insert(after) {
                    let mut path = history.clone();
                    path.push(action);
                    pending.push_back((after, path));
                }
            }
        }
        assert_eq!((seen.len(), edges, denied, blocked, accepted),
            (88, 1496, 1170, 10, 316));
    }

    #[test]
    fn repeated_operation_ids_cannot_resurrect_retired_tickets() {
        let limits = Limits { max_locks: 2, max_entries: 2, max_per_lock: 2, max_bytes: 8 };
        let mut queue = DurableLockQueues::new(19, limits).unwrap();
        let mut retired = Vec::new();
        for round in 0..64 {
            let owner = ActorKey::host_issued(1, 1).unwrap();
            let (live, head) = queue.enqueue(owner, 7, 1, 8).unwrap();
            assert!(head);
            let snapshot = queue.snapshot();
            assert_eq!(snapshot.entries, 1);
            assert_eq!(snapshot.bytes, 8);
            assert!(queue.enqueue(owner, 7, 1, 1).is_err());
            assert!(queue.enqueue(owner, 8, 2, 1).is_err());
            assert_eq!(queue.snapshot(), snapshot);
            for &old in &retired {
                assert!(queue.claim(old).is_err());
                assert!(queue.finish(old).is_err());
                assert!(queue.cancel_head(old).is_err());
                assert!(queue.cancel_waiter(old).is_err());
            }
            assert_eq!(queue.snapshot(), snapshot);
            if round % 2 == 0 {
                assert_eq!(queue.claim(live), Ok(true));
                assert_eq!(queue.finish(live), Ok(None));
            } else {
                assert_eq!(queue.cancel_head(live), Ok(None));
            }
            retired.push(live);
            assert_eq!(queue.snapshot().entries, 0);
            assert_eq!(queue.snapshot().bytes, 0);
            assert_eq!(queue.snapshot().running_actors, 0);
        }
        queue.quiesce();
        assert!(queue.drained());
        let mut fresh = DurableLockQueues::new(20, limits).unwrap();
        let (live, _) = fresh.enqueue(actor(1), 7, 1, 8).unwrap();
        let before = fresh.snapshot();
        for old in retired {
            assert!(fresh.claim(old).is_err());
            assert!(fresh.finish(old).is_err());
            assert!(fresh.cancel_head(old).is_err());
            assert!(fresh.cancel_waiter(old).is_err());
        }
        assert_eq!(fresh.snapshot(), before);
        assert_eq!(fresh.claim(live), Ok(true));
        assert_eq!(fresh.finish(live), Ok(None));
        fresh.quiesce();
        assert!(fresh.drained());
    }
}
