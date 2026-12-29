//! A small streaming reader for the Matroska that FFmpeg writes to a pipe.
//!
//! The stream is a header followed by self-contained Clusters. Keeping whole clusters and gluing
//! the header back on the front gives a valid file again, with no re-encoding and no FFmpeg call.

const CLUSTER: [u8; 4] = [0x1F, 0x43, 0xB6, 0x75];
const SEGMENT: u32 = 0x1853_8067;

#[derive(Debug, Clone)]
pub struct Cluster {
    pub bytes: Vec<u8>,
    /// Timestamp of the first block, in microseconds from the start of the session.
    pub start_us: i64,
    /// Timestamp of the last block.
    pub end_us: i64,
    /// Whether the first video block is a keyframe, so a clip may begin here.
    pub keyframe: bool,
}

#[derive(Debug)]
pub enum Item {
    Header(Vec<u8>),
    Cluster(Cluster),
}

#[derive(Default)]
pub struct Parser {
    buffer: Vec<u8>,
    header_done: bool,
}

/// An EBML element ID keeps its length marker.
fn element_id(data: &[u8]) -> Option<(u32, usize)> {
    let first = *data.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 4 || data.len() < len {
        return None;
    }
    Some((data[..len].iter().fold(0, |v, b| (v << 8) | *b as u32), len))
}

/// An EBML size drops the marker. `None` in the value means "unknown size".
fn vint(data: &[u8]) -> Option<(Option<u64>, usize)> {
    let first = *data.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || data.len() < len {
        return None;
    }
    let mask = if len == 8 { 0 } else { 0xFFu8 >> len };
    let value = data[1..len].iter().fold((first & mask) as u64, |v, b| (v << 8) | *b as u64);
    let unknown = value == (1u64 << (7 * len)) - 1;
    Some(((!unknown).then_some(value), len))
}

fn uint(data: &[u8]) -> u64 {
    data.iter().fold(0, |v, b| (v << 8) | *b as u64)
}

/// Reads the timing and keyframe flag out of a complete cluster body.
fn inspect(body: &[u8]) -> Option<(i64, i64, bool)> {
    let (mut at, mut base) = (0, 0i64);
    let (mut first, mut last, mut key) = (None, 0, false);
    while at < body.len() {
        let (id, id_len) = element_id(&body[at..])?;
        let (size, size_len) = vint(&body[at + id_len..])?;
        let start = at + id_len + size_len;
        let data = body.get(start..start + size? as usize)?;
        // Block header: track number (vint), int16 relative time, flags.
        let block = |d: &[u8]| -> Option<(u64, i64, u8)> {
            let (track, n) = vint(d)?;
            let rel = i16::from_be_bytes([*d.get(n)?, *d.get(n + 1)?]) as i64;
            Some((track?, rel, *d.get(n + 2)?))
        };
        let found = match id {
            0xE7 => {
                base = uint(data) as i64;
                None
            }
            // SimpleBlock carries its keyframe flag.
            0xA3 => block(data).map(|(t, rel, flags)| (t, rel, flags & 0x80 != 0)),
            // BlockGroup: a keyframe is a block with no ReferenceBlock.
            0xA0 => {
                let (mut inner, mut found, mut refers) = (0, None, false);
                while inner < data.len() {
                    let (id, a) = element_id(&data[inner..])?;
                    let (size, b) = vint(&data[inner + a..])?;
                    let s = inner + a + b;
                    let d = data.get(s..s + size? as usize)?;
                    match id {
                        0xA1 => found = block(d),
                        0xFB => refers = true,
                        _ => {}
                    }
                    inner = s + d.len();
                }
                found.map(|(t, rel, _)| (t, rel, !refers))
            }
            _ => None,
        };
        if let Some((track, rel, is_key)) = found {
            let time = (base + rel) * 1000; // FFmpeg writes a 1 ms timestamp scale.
            if track == 1 {
                if first.is_none() {
                    first = Some(time);
                    key = is_key;
                }
                last = last.max(time);
            }
        }
        at = start + data.len();
    }
    Some((first?, last, key))
}

impl Parser {
    pub fn push(&mut self, data: &[u8], out: &mut Vec<Item>) {
        self.buffer.extend_from_slice(data);
        if !self.header_done {
            match self.header_end() {
                Some(end) => {
                    out.push(Item::Header(self.buffer.drain(..end).collect()));
                    self.header_done = true;
                }
                None => return,
            }
        }
        loop {
            if self.buffer.len() < 12 {
                return;
            }
            let Some((id, id_len)) = element_id(&self.buffer) else { return self.resync() };
            let Some((Some(size), size_len)) = vint(&self.buffer[id_len..]) else { return self.resync() };
            let total = id_len + size_len + size as usize;
            if self.buffer.len() < total {
                return;
            }
            let bytes: Vec<u8> = self.buffer.drain(..total).collect();
            if id.to_be_bytes() == CLUSTER {
                if let Some((start_us, end_us, keyframe)) = inspect(&bytes[id_len + size_len..]) {
                    out.push(Item::Cluster(Cluster { bytes, start_us, end_us, keyframe }));
                }
            }
            // Cues and tags written at the end are not needed.
        }
    }

    /// Where the first cluster begins, once it has been seen.
    fn header_end(&self) -> Option<usize> {
        let mut at = 0;
        while at < self.buffer.len() {
            let (id, id_len) = element_id(&self.buffer[at..])?;
            if id.to_be_bytes() == CLUSTER {
                return Some(at);
            }
            let (size, size_len) = vint(&self.buffer[at + id_len..])?;
            // Step inside the Segment; step over everything else.
            at += id_len + size_len + if id == SEGMENT { 0 } else { size? as usize };
        }
        None
    }

    /// Skips damaged bytes up to the next cluster.
    fn resync(&mut self) {
        let next = self.buffer.windows(4).skip(1).position(|w| w == CLUSTER);
        let cut = next.map_or(self.buffer.len().saturating_sub(3), |n| n + 1);
        self.buffer.drain(..cut);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sizes() {
        assert_eq!(vint(&[0x81]), Some((Some(1), 1)));
        assert_eq!(vint(&[0x40, 0x7F]), Some((Some(127), 2)));
        assert_eq!(vint(&[0xFF]), Some((None, 1)));
    }
}
