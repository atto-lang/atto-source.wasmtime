//! Standalone host contract oracle; not Wasmtime guest execution.
pub fn incremental_ok(base:u64,target:u64,count:u64,limit:u64,flags:u32)->bool {
    flags==15 && target.checked_sub(base)==Some(count) && count<=limit
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhaustive_boundaries() {
        let v=[0,1,2,(1u64<<63)-1,1u64<<63,u64::MAX-1,u64::MAX];
        let mut checks=0;
        for a in v {for b in v {for k in v {for l in v {for f in 0..32 {
            let expected=f==15 && b>=a && u128::from(a)+u128::from(k)==u128::from(b) && k<=l;
            assert_eq!(incremental_ok(a,b,k,l,f),expected);checks+=1;
        }}}}}
        assert_eq!(checks,76832);
        println!("RUST_INCREMENTAL_GUARD_PASS checks={checks}");
    }
}
