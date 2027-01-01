//! Modes 1 to 3, written by releases 0.1 to 0.5 (one image in the primary HDU). Read-only: new files use mode 4.
use crate::{fast, float, int16, io::{unzl, volume, Reader, Res, BAD}, lattice};

/// `body` starts after the mode byte. `v1`: files of release 0.1, without an exception list.
pub fn decode(mode: u8, body: &[u8], v1: bool, max: usize) -> Res<Vec<u8>> {
    let mut r = Reader::new(body);
    if mode != 2 { r.u32()?; } // header length, redundant
    let mut out = unzl(r.blob()?, max)?;
    let tail = unzl(r.blob()?, max)?;
    let (w, h) = (r.u32()? as usize, r.u32()? as usize);
    if mode == 2 {
        let np = r.u32()? as usize; volume(w, h, np, max)?;
        out.extend_from_slice(&float::decode(r.rest(), w, h, np, None)?);
        out.extend_from_slice(&tail);
        return Ok(out);
    }
    let n = volume(w, h, 1, max)?;
    let np = r.u8()? as usize;
    let (g, c0) = (r.u32()?, r.u32()?);
    let exc = if v1 { &[][..] } else { r.blob()? };
    let (pw, ph) = match np { 1 => (w, h), 4 if w % 2 == 0 && h % 2 == 0 => (w / 2, h / 2), _ => return Err(BAD) };
    let planes: Vec<Vec<u16>> = if mode == 3 { int16::decode(r.rest(), pw, ph, np)? } else {
        let chunks = (0..np).map(|_| r.blob()).collect::<Res<Vec<_>>>()?;
        float::parallel(np, |i| fast::decode_plane(chunks[i], pw, ph)).into_iter().collect::<Res<_>>()?
    };
    let mut k = if np == 1 { planes.concat() } else {
        let mut k = vec![0u16; n];
        for (i, p) in planes.iter().enumerate() { for y in 0..ph { for x in 0..pw { k[(2 * y + i / 2) * w + 2 * x + i % 2] = p[y * pw + x]; } } }
        k
    };
    for v in &mut k { *v = (*v as u32).wrapping_mul(g).wrapping_add(c0) as u16; }
    lattice::apply_exceptions(&mut k, exc)?;
    out.extend(k.iter().flat_map(|v| (v ^ 0x8000).to_be_bytes()));
    out.extend_from_slice(&tail);
    Ok(out)
}

/// Encoder of release 0.5, kept to test that such files stay readable.
#[cfg(test)]
pub fn encode(file: &[u8], level: crate::Level) -> Vec<u8> {
    use crate::{io::{put_blob, wr32, zl}, Level};
    let h = crate::hdu::head(file).expect("test files have a header");
    let (w, hh) = (h.dims[0], h.dims[1]);
    let n = w * hh * (h.bitpix.unsigned_abs() as usize / 8);
    let (head, px, tail) = (&file[..h.len], &file[h.len..h.len + n], &file[h.len + n..]);
    let mut out = crate::MAGIC.to_vec();
    if h.bitpix == -32 {
        out.push(2);
        put_blob(&mut out, &zl(head)); put_blob(&mut out, &zl(tail));
        for v in [w, hh, 1] { wr32(&mut out, v as u32); }
        out.extend_from_slice(&float::encode(px, w, hh, 1, None));
        return out;
    }
    let vals: Vec<u16> = px.chunks_exact(2).map(|c| (u16::from_be_bytes([c[0], c[1]])) ^ 0x8000).collect();
    let (g, c0) = lattice::find_lattice(&vals);
    let k: Vec<u16> = vals.iter().map(|&v| ((v as u32).saturating_sub(c0) / g) as u16).collect();
    let exc = lattice::pack_exceptions(&vals, &k, g, c0);
    let split = h.bayer && w % 2 == 0 && hh % 2 == 0;
    let (pw, ph, planes) = if split {
        let (pw, ph) = (w / 2, hh / 2);
        (pw, ph, (0..4).map(|i| (0..pw * ph).map(|j| k[(2 * (j / pw) + i / 2) * w + 2 * (j % pw) + i % 2]).collect()).collect::<Vec<Vec<u16>>>())
    } else { (w, hh, vec![k]) };
    out.push(if level == Level::Fast { 1 } else { 3 });
    wr32(&mut out, h.len as u32); put_blob(&mut out, &zl(head)); put_blob(&mut out, &zl(tail));
    wr32(&mut out, w as u32); wr32(&mut out, hh as u32);
    out.push(planes.len() as u8); wr32(&mut out, g); wr32(&mut out, c0); put_blob(&mut out, &exc);
    if level == Level::Max { out.extend_from_slice(&int16::encode(&planes.iter().map(|p| &p[..]).collect::<Vec<_>>(), pw, ph)); return out; }
    let vmax = planes.iter().flatten().copied().max().unwrap() as u32;
    for p in &planes { put_blob(&mut out, &fast::encode_plane(p, pw, ph, vmax)); }
    out
}
