//! BIFF strings may span CONTINUE records and change character width at each boundary.
//! Count declared UTF-16 units without constructing any string, so repeated references
//! cannot inflate a small workbook into an unbounded number of cloned cell strings.
use super::{Res, BIG, INVALID};

struct Fragments<'a> { parts: Vec<&'a [u8]>, i: usize, at: usize }
impl Fragments<'_> {
    fn remainder(&self) -> usize { self.parts.get(self.i).map_or(0,|p|p.len()-self.at) }
    fn next(&mut self) -> Res<()> {
        self.i+=1; self.at=0;
        if self.parts.get(self.i).is_none_or(|p|p.is_empty()) {return Err(INVALID.into());} Ok(())
    }
    fn byte(&mut self)->Res<u8>{if self.remainder()==0 {self.next()?;} let v=self.parts[self.i][self.at];self.at+=1;Ok(v)}
    fn short(&mut self)->Res<usize>{Ok(usize::from(u16::from_le_bytes([self.byte()?,self.byte()?])))}
    fn long(&mut self)->Res<usize>{Ok(u32::from_le_bytes([self.byte()?,self.byte()?,self.byte()?,self.byte()?]) as usize)}
    fn skip(&mut self,mut n:usize)->Res<()> {while n>0 {if self.remainder()==0 {self.next()?;}let k=n.min(self.remainder());self.at+=k;n-=k;}Ok(())}
}
pub(super) fn lengths(first:&[u8],mut rest:&[u8])->Res<Vec<u32>> {
    let mut parts=vec![first];
    while rest.starts_with(&[0x3c,0]) {
        let len=u16::from_le_bytes(rest.get(2..4).ok_or(INVALID)?.try_into().unwrap()) as usize;
        if len==0 || parts.len()>65536{return Err(INVALID.into());}
        parts.push(rest.get(4..4+len).ok_or(INVALID)?);rest=&rest[4+len..];
    }
    let mut f=Fragments{parts,i:0,at:0};f.long()?;let count=f.long()?;
    if count>1_000_000{return Err(BIG.into());}
    let mut out=Vec::new();let mut total=0;
    // Calamine reads all physical strings, regardless of the declared count. Bound
    // both: malformed trailing strings must not bypass the same allocation checks.
    while f.remainder()!=0 || f.i+1<f.parts.len() {
        let mut units=f.short()?;if units>32767 || out.len()==count {return Err(INVALID.into());}
        out.push(units as u32*3);total+=units;if total>16*1024*1024{return Err(BIG.into());}
        let flags=f.byte()?;let mut width=1+usize::from(flags&1);
        let runs=if flags&8!=0 {f.short()?}else{0};let ext=if flags&4!=0 {f.long()?}else{0};
        while units>0 {
            if f.remainder()==0 {f.next()?;width=1+usize::from(f.byte()?&1);}
            let k=units.min(f.remainder()/width);if k==0{return Err(INVALID.into());}
            units-=k;f.at+=k*width;
        }
        f.skip(runs*4+ext)?;
    }
    if out.len()!=count{return Err(INVALID.into());}Ok(out)
}
