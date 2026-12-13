//! Test-only identity binding between reference and native executions.
//! The receipt is local test evidence, not a trust anchor or signature.
use std::{error::Error,path::Path};
use sha2::{Digest,Sha256};
const CASES:[&str;4]=["scalar_direct","scalar_wrappers","scalar_signed","scalar_overflow"];
type Failure=Box<dyn Error>;
fn hex(s:&str,n:usize)->bool{
    s.len()==n && s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))
}
fn parse<'a>(text:&'a str,producer:&str)->Result<[[&'a str;3];4],Failure>{
    if !hex(producer,40) || !text.ends_with('\n'){return Err("invalid parity receipt framing".into());}
    let mut lines=text.strip_suffix('\n').unwrap().split('\n');
    if lines.next()!=Some(format!("atto-source-parity-v1 {producer}").as_str()){
        return Err("parity producer mismatch".into());
    }
    let mut result=[["";3];4];
    for (i,name) in CASES.iter().enumerate(){
        let mut fields=lines.next().ok_or("missing parity row")?.split(' ');
        if fields.next()!=Some(*name){return Err("unexpected parity case order or identity".into());}
        for digest in &mut result[i]{
            *digest=fields.next().ok_or("missing parity digest")?;
            if !hex(digest,64){return Err("invalid parity digest".into());}
        }
        if fields.next().is_some(){return Err("extra parity field".into());}
    }
    if lines.next().is_some(){return Err("extra parity row".into());}
    Ok(result)
}
fn bounded(path:&Path,max:u64)->Result<Vec<u8>,Failure>{
    super::io::bounded_regular_file(path.to_str().ok_or("non-UTF8 fixture path")?,max)
}
fn matches_digest(bytes:&[u8],expected:&str)->bool{
    format!("{:x}",Sha256::digest(bytes))==expected
}
pub(super) fn verified_wasm(dir:&Path,producer:&str)->Result<Vec<(&'static str,Vec<u8>)>,Failure>{
    let receipt=bounded(&dir.join("source-parity-v1.txt"),4096)?;
    let rows=parse(std::str::from_utf8(&receipt)?,producer)?;
    let source_dir=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/atto-source-fixtures");
    let mut artifacts=Vec::new();
    for (i,name) in CASES.into_iter().enumerate(){
        let source=bounded(&source_dir.join(format!("{name}.atto")),1024*1024)?;
        let wasm=bounded(&dir.join(format!("{name}.wasm")),1024*1024)?;
        let esm=bounded(&dir.join(format!("{name}.mjs")),1024*1024)?;
        if !matches_digest(&source,rows[i][0]) || !matches_digest(&wasm,rows[i][1]) || !matches_digest(&esm,rows[i][2]){
            return Err(format!("parity digest mismatch: {name}").into());
        }
        // Preserve this checked in-memory snapshot for validation/compilation.
        artifacts.push((name,wasm));
    }
    Ok(artifacts)
}
#[test]
fn receipt_shape_and_content_controls(){
    let producer="a".repeat(40);
    let digest="b".repeat(64);
    let mut text=format!("atto-source-parity-v1 {producer}\n");
    for name in CASES{ text.push_str(&format!("{name} {digest} {digest} {digest}\n")); }
    assert!(parse(&text,&producer).is_ok());
    assert!(parse(&text,&"c".repeat(40)).is_err());
    assert!(parse(text.trim_end(),&producer).is_err());
    for mutant in [
        text.replace("scalar_wrappers","scalar_direct"),
        text.replace("scalar_direct","unknown"),
        text.replace(&digest,&"B".repeat(64)),
        text.replace(&digest,&"b".repeat(63)),
        text.replace("scalar_direct ","scalar_direct  "),
        format!("{text}\n"),
        text.lines().take(4).collect::<Vec<_>>().join("\n")+"\n",
    ]{assert!(parse(&mutant,&producer).is_err());}
    let a=b"exact snapshot";
    let pin=format!("{:x}",Sha256::digest(a));
    assert!(matches_digest(a,&pin));
    assert!(!matches_digest(b"other snapshot",&pin));
}
