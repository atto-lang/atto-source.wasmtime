//! Actor-local two-column SoA host oracle for future compiled inverted classes.
//!
//! NOT a guest ABI, compiler lowering, an actor scheduler, or proof of guest
//! execution. No imported host functions are added to the sealed Wasm profile.
//! The Rust side keeps two bounded scalar columns contiguous and validates
//! opaque owner + incarnation + arena identity + slot generation on every use.
//! Every operation after construction is free of dynamic allocation.

use std::sync::atomic::{compiler_fence, Ordering};
use std::sync::Arc;

const MAX_ROWS: usize = 256;
type Outcome<T> = Result<T, &'static str>;

#[derive(Clone)]
pub struct RowHandle {
    owner: u64,
    incarnation: u64,
    slot: usize,
    generation: u64,
    identity: Arc<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowSnapshot {
    pub x: i64,
    pub y: i64,
    pub layout_epoch: u64,
}

/// Fixed-capacity, two-field scalar SoA: x[slot] and y[slot].
/// Boxed slices cannot silently grow when actor turns churn.
pub struct ActorLocalColumns {
    owner: u64,
    incarnation: u64,
    identity: Arc<()>,
    x: Box<[i64]>,
    y: Box<[i64]>,
    generations: Box<[u64]>,
    live: Box<[u8]>,
    used: usize,
    layout_epoch: u64,
    closed: bool,
}

impl ActorLocalColumns {
    pub fn new(owner: u64, incarnation: u64, capacity: usize) -> Outcome<Self> {
        if owner == 0 || incarnation == 0 || !(1..=MAX_ROWS).contains(&capacity) {
            return Err("invalid actor SoA owner, incarnation or capacity");
        }
        Ok(Self {
            owner,
            incarnation,
            identity: Arc::new(()),
            x: vec![0; capacity].into_boxed_slice(),
            y: vec![0; capacity].into_boxed_slice(),
            generations: vec![1; capacity].into_boxed_slice(),
            live: vec![0; capacity].into_boxed_slice(),
            used: 0,
            layout_epoch: 1,
            closed: false,
        })
    }

    pub fn capacity(&self) -> usize { self.x.len() }
    pub fn len(&self) -> usize { self.used }
    pub fn epoch(&self) -> u64 { self.layout_epoch }

    fn checked_slot(&self, handle: &RowHandle) -> Outcome<usize> {
        if self.closed { return Err("actor SoA is closed"); }
        if handle.owner != self.owner ||
            handle.incarnation != self.incarnation ||
            !Arc::ptr_eq(&handle.identity, &self.identity) {
            return Err("foreign actor SoA handle");
        }
        if handle.slot >= self.capacity() ||
            self.live[handle.slot] != 1 ||
            self.generations[handle.slot] != handle.generation {
            return Err("stale actor SoA row handle");
        }
        Ok(handle.slot)
    }

    pub fn insert(&mut self, x: i64, y: i64) -> Outcome<RowHandle> {
        if self.closed { return Err("actor SoA is closed"); }
        let next = self.layout_epoch.checked_add(1).ok_or("layout epoch exhausted")?;
        let slot = self.live.iter().position(|live| *live == 0)
            .ok_or("actor SoA capacity exhausted")?;
        self.x[slot] = x;
        self.y[slot] = y;
        self.live[slot] = 1;
        self.used += 1;
        self.layout_epoch = next;
        Ok(RowHandle {
            owner: self.owner,
            incarnation: self.incarnation,
            slot,
            generation: self.generations[slot],
            identity: Arc::clone(&self.identity),
        })
    }

    // Dense owners never erase rows. Keep their append path constant-time
    // without changing the sparse first-free policy of insert().
    fn append_dense(&mut self, expected_row: usize, x: i64, y: i64) -> Outcome<RowHandle> {
        if self.closed { return Err("actor SoA is closed"); }
        if expected_row != self.used { return Err("unexpected row"); }
        let next = self.layout_epoch.checked_add(1).ok_or("layout epoch exhausted")?;
        if expected_row >= self.capacity() { return Err("actor SoA capacity exhausted"); }
        if self.live[expected_row] != 0 { return Err("dense row is already live"); }
        self.x[expected_row] = x;
        self.y[expected_row] = y;
        self.live[expected_row] = 1;
        self.used += 1;
        self.layout_epoch = next;
        Ok(RowHandle {
            owner: self.owner, incarnation: self.incarnation, slot: expected_row,
            generation: self.generations[expected_row], identity: Arc::clone(&self.identity),
        })
    }

    pub fn snapshot(&self, handle: &RowHandle) -> Outcome<RowSnapshot> {
        let slot = self.checked_slot(handle)?;
        Ok(RowSnapshot {
            x: self.x[slot],
            y: self.y[slot],
            layout_epoch: self.layout_epoch,
        })
    }

    /// Transactional checked numeric update: overflow on either column
    /// changes neither column nor layout epoch.
    pub fn move_by(&mut self, handle: &RowHandle, dx: i64, dy: i64) -> Outcome<()> {
        let slot = self.checked_slot(handle)?;
        let x = self.x[slot].checked_add(dx).ok_or("actor SoA x overflow")?;
        let y = self.y[slot].checked_add(dy).ok_or("actor SoA y overflow")?;
        let next = self.layout_epoch.checked_add(1).ok_or("layout epoch exhausted")?;
        self.x[slot] = x;
        self.y[slot] = y;
        self.layout_epoch = next;
        Ok(())
    }

    pub fn erase(&mut self, handle: &RowHandle) -> Outcome<()> {
        let slot = self.checked_slot(handle)?;
        let next_generation = self.generations[slot].checked_add(1)
            .ok_or("SoA row generation exhausted")?;
        let next_epoch = self.layout_epoch.checked_add(1)
            .ok_or("layout epoch exhausted")?;
        // Volatile writes prevent this explicit retirement scrub from being
        // optimized away as an ordinary dead store.
        unsafe {
            std::ptr::write_volatile(&mut self.x[slot], 0);
            std::ptr::write_volatile(&mut self.y[slot], 0);
        }
        compiler_fence(Ordering::SeqCst);
        self.generations[slot] = next_generation;
        self.live[slot] = 0;
        self.used -= 1;
        self.layout_epoch = next_epoch;
        Ok(())
    }

    fn scrub_columns(&mut self) {
        for value in self.x.iter_mut().chain(self.y.iter_mut()) {
            unsafe { std::ptr::write_volatile(value, 0); }
        }
        compiler_fence(Ordering::SeqCst);
        self.live.fill(0);
        self.used = 0;
    }

    pub fn close(&mut self) -> Outcome<()> {
        if self.closed { return Err("actor SoA already closed"); }
        self.scrub_columns();
        self.closed = true;
        Ok(())
    }
}

impl Drop for ActorLocalColumns {
    fn drop(&mut self) {
        if !self.closed {
            self.scrub_columns();
            self.closed = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_is_bounded_and_churn_reuses_slots_without_old_authority() {
        let mut rows = ActorLocalColumns::new(9, 1, 2).unwrap();
        let first = rows.insert(5, 8).unwrap();
        let another = rows.insert(11, 13).unwrap();
        assert!(rows.insert(99, 99).is_err());
        assert_eq!(rows.capacity(), 2);
        assert_eq!(rows.len(), 2);
        rows.erase(&first).unwrap();
        assert!(rows.snapshot(&first).is_err());
        let mut current = rows.insert(21, 34).unwrap();
        assert!(rows.snapshot(&first).is_err());
        assert_eq!(rows.snapshot(&current).unwrap().x, 21);
        assert_eq!(rows.snapshot(&another).unwrap().y, 13);
        for _ in 0..128 {
            let stale = current.clone();
            rows.erase(&current).unwrap();
            current = rows.insert(21, 34).unwrap();
            assert!(rows.snapshot(&stale).is_err());
            assert_eq!(rows.snapshot(&current).unwrap().y, 34);
            assert_eq!(rows.capacity(), 2);
            // Every successful operation here reuses a preallocated slot.
        }
    }

    #[test]
    fn owner_and_incarnation_are_insufficient_without_arena_identity() {
        let mut left = ActorLocalColumns::new(42, 7, 1).unwrap();
        let mut right = ActorLocalColumns::new(42, 7, 1).unwrap();
        let a = left.insert(1, 2).unwrap();
        right.insert(3, 4).unwrap();
        assert!(right.snapshot(&a).is_err(), "same actor labels do not grant authority");
        assert!(right.erase(&a).is_err());
        assert_eq!(right.len(), 1);
    }

    #[test]
    fn checked_move_is_atomic_and_snapshots_are_detached_values() {
        let mut rows = ActorLocalColumns::new(42, 3, 1).unwrap();
        let h = rows.insert(i64::MAX, -3).unwrap();
        let prior = rows.snapshot(&h).unwrap();
        assert!(rows.move_by(&h, 1, 5).is_err());
        assert_eq!(rows.snapshot(&h).unwrap(), prior);
        rows.move_by(&h, -1, 5).unwrap();
        assert_eq!(rows.snapshot(&h).unwrap().x, i64::MAX-1);
        assert_eq!(rows.snapshot(&h).unwrap().y, 2);
        assert_eq!(prior.y, -3, "prior scalar snapshot must not alias columns");
    }

    #[test]
    fn close_scrubs_both_columns_and_revokes_handles() {
        let mut rows = ActorLocalColumns::new(1, 1, 2).unwrap();
        let old = rows.insert(42, -17).unwrap();
        rows.close().unwrap();
        assert_eq!(&*rows.x, &[0, 0]);
        assert_eq!(&*rows.y, &[0, 0]);
        assert_eq!(rows.len(), 0);
        assert!(rows.snapshot(&old).is_err());
        assert!(rows.insert(1, 1).is_err());
        assert!(rows.close().is_err());
    }

    #[test]
    fn rejects_invalid_quota_and_actor_identity() {
        for capacity in [0, MAX_ROWS+1, usize::MAX] {
            assert!(ActorLocalColumns::new(1, 1, capacity).is_err());
        }
        assert!(ActorLocalColumns::new(0, 1, 1).is_err());
        assert!(ActorLocalColumns::new(1, 0, 1).is_err());
        assert!(ActorLocalColumns::new(1, 1, MAX_ROWS).is_ok());
    }

    #[test]
    fn generation_exhaustion_cannot_erase_or_reissue_a_live_row() {
        let mut rows = ActorLocalColumns::new(2, 9, 1).unwrap();
        let handle = rows.insert(7, 11).unwrap();
        rows.generations[handle.slot] = u64::MAX;
        let final_handle = RowHandle {
            generation: u64::MAX,
            ..handle.clone()
        };
        let before = rows.snapshot(&final_handle).unwrap();
        assert_eq!(rows.erase(&final_handle), Err("SoA row generation exhausted"));
        assert_eq!(rows.snapshot(&final_handle).unwrap(), before);
        assert_eq!(rows.len(), 1);
        assert!(rows.insert(1, 2).is_err(), "overflow cannot free a live row");
        // The previous handle remains stale despite the same owner/slot.
        assert!(rows.snapshot(&handle).is_err());
    }

    #[test]
    fn epoch_exhaustion_cannot_partially_update_or_erase_fields() {
        let mut rows = ActorLocalColumns::new(2, 9, 1).unwrap();
        let handle = rows.insert(13, 21).unwrap();
        rows.layout_epoch = u64::MAX;
        let before = rows.snapshot(&handle).unwrap();
        assert_eq!(rows.move_by(&handle, 1, 1), Err("layout epoch exhausted"));
        assert_eq!(rows.erase(&handle), Err("layout epoch exhausted"));
        assert_eq!(rows.snapshot(&handle).unwrap(), before);
        assert_eq!(rows.len(), 1);
        rows.close().unwrap();
        assert_eq!(&*rows.x, &[0]);
        assert_eq!(&*rows.y, &[0]);
    }

}

// Restricted dense two-i64 owner contract over the existing host SoA.
// This is a host oracle, not an imported Wasm ABI or guest execution proof.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PairSchema {
    pub nominal: String,
    pub fields: [String; 2],
    pub mutable: [bool; 2],
    pub exported: bool,
}
impl PairSchema {
    fn valid(&self) -> bool {
        let valid = |s: &str| !s.is_empty() && s.len() < 64 && !s.contains('\0');
        valid(&self.nominal) && self.fields.iter().all(|s| valid(s)) && self.fields[0] != self.fields[1]
    }
}
pub struct ScopedPairOwner {
    columns: ActorLocalColumns,
    schema: PairSchema,
}
impl ScopedPairOwner {
    pub fn new(owner: u64, incarnation: u64, capacity: usize, schema: PairSchema) -> Outcome<Self> {
        if !schema.valid() { return Err("invalid pair schema"); }
        Ok(Self { columns: ActorLocalColumns::new(owner, incarnation, capacity)?, schema })
    }
    pub fn generation(&self) -> u64 { self.columns.epoch() }
    pub fn len(&self) -> usize { self.columns.len() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn capacity(&self) -> usize { self.columns.capacity() }
    /// Only an initialized dense row at the current owner generation can
    /// mint a handle. The capacity tail never grants access.
    pub fn row(&self, generation: u64, index: usize) -> Outcome<RowHandle> {
        if self.columns.closed { return Err("closed owner"); }
        if generation != self.generation() { return Err("stale owner generation"); }
        if index >= self.len() || self.columns.live[index] != 1 {
            return Err("uninitialized row");
        }
        Ok(RowHandle {
            owner: self.columns.owner, incarnation: self.columns.incarnation, slot: index,
            generation: self.columns.generations[index], identity: Arc::clone(&self.columns.identity),
        })
    }
    pub fn append_zeroed_row(&mut self, generation: u64, expected_row: usize) -> Outcome<(RowHandle,u64)> {
        self.append(generation, expected_row, 0, 0)
    }
    pub fn validate_empty(&self, generation: u64, capacity: usize, schema: &PairSchema) -> Outcome<()> {
        if self.columns.closed { return Err("closed owner"); }
        if generation != self.generation() { return Err("stale owner generation"); }
        if capacity != self.columns.capacity() || schema != &self.schema || !self.is_empty() {
            return Err("owner schema or capacity mismatch");
        }
        Ok(())
    }
    pub fn append(&mut self, generation: u64, expected_row: usize, x: i64, y: i64) -> Outcome<(RowHandle,u64)> {
        if generation != self.generation() { return Err("stale owner generation"); }
        if expected_row != self.len() { return Err("unexpected row"); }
        // No erase is exposed by this wrapper, so [0,len) stays dense.
        let handle = self.columns.append_dense(expected_row,x,y)?;
        Ok((handle,self.generation()))
    }
    fn slot(&self, handle: &RowHandle, generation: u64, field: usize) -> Outcome<usize> {
        if generation != self.generation() { return Err("stale owner generation"); }
        if field >= 2 { return Err("unknown field"); }
        self.columns.checked_slot(handle)
    }
    pub fn read_lease(&self, handle: &RowHandle, generation: u64, field: usize) -> Outcome<PairRead<'_>> {
        let slot = self.slot(handle,generation,field)?;
        let cell = if field == 0 { &self.columns.x[slot] } else { &self.columns.y[slot] };
        Ok(PairRead { cell, thread_bound: std::marker::PhantomData })
    }
    pub fn write_lease(&mut self, handle: &RowHandle, generation: u64, field: usize) -> Outcome<PairWrite<'_>> {
        let slot = self.slot(handle,generation,field)?;
        if !self.schema.mutable[field] { return Err("immutable field"); }
        let cell = if field == 0 { &mut self.columns.x[slot] } else { &mut self.columns.y[slot] };
        Ok(PairWrite { cell, thread_bound: std::marker::PhantomData })
    }
    pub fn close(&mut self) -> Outcome<()> { self.columns.close() }
}
pub struct PairRead<'a> {
    cell: &'a i64,
    thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl PairRead<'_> { pub fn read(&self) -> i64 { *self.cell } }
pub struct PairWrite<'a> {
    cell: &'a mut i64,
    thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl PairWrite<'_> {
    pub fn read(&self) -> i64 { *self.cell }
    pub fn write(&mut self, value: i64) { *self.cell = value; }
}

#[cfg(test)]
mod scoped_pair_tests {
    use super::*;
    fn schema() -> PairSchema {
        PairSchema { nominal: "Pair".into(), fields: ["left".into(),"right".into()],
            mutable: [true,false], exported: false }
    }
    #[test]
    fn exact_schema_transaction_and_same_owner_values() {
        let mut a = ScopedPairOwner::new(1,1,2,schema()).unwrap();
        assert_eq!(a.validate_empty(1,2,&schema()),Ok(()));
        let mut bad = schema(); bad.fields.swap(0,1);
        assert!(a.validate_empty(1,2,&bad).is_err());
        assert!(a.append(1,1,11,12).is_err());
        assert_eq!((a.len(),a.generation()),(0,1));
        let (row,g) = a.append(1,0,11,12).unwrap();
        assert_eq!(g,2);
        assert!(a.write_lease(&row,g,1).is_err());
        {
            let mut w = a.write_lease(&row,g,0).unwrap();
            assert_eq!(w.read(),11); w.write(42);
        }
        let left = a.read_lease(&row,g,0).unwrap();
        let right = a.read_lease(&row,g,1).unwrap();
        assert_eq!((left.read(),right.read()),(42,12));
        assert!(a.append(1,1,99,99).is_err());
        assert_eq!((a.len(),a.generation()),(1,2));
        let (_,next) = a.append(g,1,7,8).unwrap();
        assert!(a.read_lease(&row,g,0).is_err());
        assert_eq!(a.read_lease(&row,next,0).unwrap().read(),42);
        assert!(a.append(next,2,99,99).is_err());
        assert_eq!((a.len(),a.generation()),(2,next));
    }
    #[test]
    fn dense_prefix_capacity_matrix_and_failure_atomicity() {
        for cap in 1..=MAX_ROWS {
            let mut a = ScopedPairOwner::new(1,1,cap,schema()).unwrap();
            assert_eq!(a.capacity(), cap);
            let mut wrong = schema(); wrong.exported = true;
            assert!(a.validate_empty(1,cap,&wrong).is_err());
            assert!(a.row(1,0).is_err());
            for i in 0..cap {
                let g = a.generation();
                assert!(a.row(g,i).is_err());
                assert!(a.append_zeroed_row(g,i+1).is_err());
                assert_eq!((a.len(),a.generation()),(i,g));
                let (h,next) = a.append_zeroed_row(g,i).unwrap();
                assert_eq!(h.slot,i);
                assert_eq!(next,g+1);
                assert!(a.row(g,i).is_err());
                assert!(a.read_lease(&h,g,0).is_err());
                assert_eq!(a.read_lease(&h,next,0).unwrap().read(),0);
                assert_eq!(a.read_lease(&h,next,1).unwrap().read(),0);
                a.write_lease(&h,next,0).unwrap().write(i as i64);
                assert!(a.write_lease(&h,next,1).is_err());
            }
            let g = a.generation();
            assert!(a.append_zeroed_row(g,cap).is_err());
            assert_eq!((a.len(),a.generation()),(cap,g));
            for i in 0..cap {
                let h = a.row(g,i).unwrap();
                assert_eq!(a.read_lease(&h,g,0).unwrap().read(),i as i64);
                assert_eq!(a.read_lease(&h,g,1).unwrap().read(),0);
            }
            a.close().unwrap();
            assert!(a.row(g,0).is_err());
        }
        let mut a = ScopedPairOwner::new(1,1,2,schema()).unwrap();
        a.columns.layout_epoch = u64::MAX;
        assert!(a.append_zeroed_row(u64::MAX,0).is_err());
        assert_eq!(a.len(),0);
        assert_eq!(&*a.columns.x,&[0,0]);
        assert_eq!(&*a.columns.y,&[0,0]);
        assert_eq!(&*a.columns.live,&[0,0]);
        println!("DENSE_PREFIX_MATRIX_PASS capacities=256 appends=32896 final_scalar_reads=65792");
    }
    #[test]
    fn foreign_identity_unwind_and_close() {
        let mut a = ScopedPairOwner::new(1,1,1,schema()).unwrap();
        let mut b = ScopedPairOwner::new(1,1,1,schema()).unwrap();
        let (row,g) = a.append(1,0,11,12).unwrap();
        let _ = b.append(1,0,99,100).unwrap();
        assert!(b.read_lease(&row,g,0).is_err());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut w = a.write_lease(&row,g,0).unwrap();
            w.write(42); panic!("unwind control");
        }));
        assert!(result.is_err());
        assert_eq!(a.read_lease(&row,g,0).unwrap().read(),42);
        a.close().unwrap();
        assert!(a.read_lease(&row,g,0).is_err());
        assert!(a.append(g,0,1,2).is_err());
    }
}
