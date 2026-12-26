//! Indexed publication-time replay. An event belongs to the epoch that exposed
//! it, even if the first symbol of its message was in an earlier segment.
//! All integers are little-endian u64. V01 has only cumulative offsets and
//! supports structural checks, not payload integrity. V02 keeps the same
//! records (sample, length, opaque bytes), with one fixed-size index entry
//! per segment: begin, end, first sample, last sample, records CRC, entry CRC.
//! The entry CRC also covers the archive nonce, span and zero-based ordinal.
//! `complete` contains magic, span, last sample, byte length, nonce, CRC.
//! Non-default clocks use V03, adding a sample step and file rate before the seal CRC.
//! All nonterminal V03 samples must follow that grid exactly.
//! CRC-64/ECMA-182 detects accidental corruption, not malicious re-signing.
//! A visit costs two passes over the intersected segments (V01 adds one
//! neighbor per side), independent of the number of other segments. A caller
//! choosing a very large span trades seek granularity for fewer index entries.
//! Only one bounded payload is retained. Completed files must remain immutable.
use super::{Epoch, Event, FS};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub const DEFAULT_SPAN: u64 = FS * 3;
const LIMIT: usize = 4 * 1024 * 1024;
const STEP: u64 = FS / 5;
const ENTRY: u64 = 48;
const V2: &[u8; 8] = b"GNSL5V02";
const V3: &[u8; 8] = b"GNSL5V03";

fn valid_step(step: u64, rate: u64) -> bool {
    (22_000_000..=80_000_000).contains(&rate)
        && rate.is_multiple_of(1000)
        && (rate / 50..=rate * 3).contains(&step)
        && step.is_multiple_of(rate / 50)
}

const TABLE: [u64; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = (i as u64) << 56;
        let mut bit = 0;
        while bit < 8 {
            c = (c << 1)
                ^ if c >> 63 != 0 {
                    0x42f0_e1eb_a9ea_3693
                } else {
                    0
                };
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};
fn crc(mut c: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        c = (c << 8) ^ TABLE[((c >> 56) as u8 ^ b) as usize];
    }
    c
}
fn checksum(words: &[u64]) -> u64 {
    words.iter().fold(0, |c, v| crc(c, &v.to_le_bytes()))
}
fn record_crc(seed: u64, t: u64, bytes: &[u8]) -> u64 {
    let c = crc(seed, &t.to_le_bytes());
    crc(crc(c, &(bytes.len() as u64).to_le_bytes()), bytes)
}
fn write_words(w: &mut impl Write, words: &[u64]) -> io::Result<()> {
    for v in words {
        w.write_all(&v.to_le_bytes())?;
    }
    Ok(())
}

// Keep even the textual event encoder bounded on caller-supplied epochs.
#[derive(Default)]
struct Payload(Vec<u8>);
impl Write for Payload {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.len() > LIMIT - self.0.len() {
            return Err(invalid());
        }
        self.0.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "incomplete or inconsistent L5 archive",
    )
}
fn word(r: &mut impl Read) -> io::Result<u64> {
    let mut b = [0; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

pub struct Writer {
    dir: PathBuf,
    index: BufWriter<File>,
    data: BufWriter<File>,
    span: u64,
    step: u64,
    rate: u64,
    last: u64,
    segment: u64,
    offset: u64,
    begin: u64,
    first: u64,
    digest: u64,
    nonce: u64,
    failed: bool,
}
impl Writer {
    /// Creates a new directory exclusively, never resuming an interrupted run.
    pub fn create(dir: &Path, span: u64) -> io::Result<Self> {
        Self::with_step(dir, span, STEP)
    }
    /// Step and span count file samples. This constructor assumes the native rate.
    pub fn with_step(dir: &Path, span: u64, step: u64) -> io::Result<Self> {
        Self::with_clock(dir, span, step, FS)
    }
    pub fn with_clock(dir: &Path, span: u64, step: u64, rate: u64) -> io::Result<Self> {
        if !valid_step(step, rate) || span < step {
            return Err(invalid());
        }
        fs::create_dir(dir)?;
        Ok(Self {
            dir: dir.into(),
            index: BufWriter::new(File::create_new(dir.join("offsets"))?),
            data: BufWriter::new(File::create_new(dir.join("records"))?),
            span,
            step,
            rate,
            last: 0,
            segment: 0,
            offset: 0,
            begin: 0,
            first: 0,
            digest: 0,
            failed: false,
            nonce: std::hash::BuildHasher::hash_one(
                &std::collections::hash_map::RandomState::new(),
                dir,
            ),
        })
    }
    fn close_segment(&mut self) -> io::Result<()> {
        let fields = [self.begin, self.offset, self.first, self.last, self.digest];
        let tag = checksum(&[
            self.nonce,
            self.span,
            self.segment,
            self.begin,
            self.offset,
            self.first,
            self.last,
            self.digest,
        ]);
        write_words(&mut self.index, &fields)?;
        write_words(&mut self.index, &[tag])?;
        self.begin = self.offset;
        self.first = 0;
        self.digest = 0;
        Ok(())
    }
    /// One indivisible epoch payload. A boundary sample closes the preceding interval.
    /// A failed write permanently disqualifies this writer from publication.
    pub fn push(&mut self, sample: u64, payload: &[u8]) -> io::Result<()> {
        if self.failed {
            return Err(invalid());
        }
        self.failed = true;
        if sample <= self.last
            || sample - self.last > self.step
            || (self.step != STEP || self.rate != FS) && !self.last.is_multiple_of(self.step)
            || payload.len() > LIMIT
            || payload.is_empty()
        {
            return Err(invalid());
        }
        let segment = (sample - 1) / self.span;
        if segment != self.segment {
            self.close_segment()?;
            self.segment = segment;
        }
        if self.first == 0 {
            self.first = sample;
        }
        let len = payload.len() as u64;
        let next = self.offset.checked_add(16 + len).ok_or_else(invalid)?;
        write_words(&mut self.data, &[sample, len])?;
        self.data.write_all(payload)?;
        self.digest = record_crc(self.digest, sample, payload);
        self.last = sample;
        self.offset = next;
        self.failed = false;
        Ok(())
    }
    pub fn epoch(&mut self, e: &Epoch) -> io::Result<()> {
        let mut buf = Payload::default();
        if self.failed {
            return Err(invalid());
        }
        self.failed = true;
        writeln!(
            buf,
            "{},epoch,{},{}",
            e.sample,
            e.channels.len(),
            e.solution.is_some()
        )?;
        for ch in &e.channels {
            writeln!(
                buf,
                "{},channel,{},{},{},{},{},{},{},{},{},{},{},{},{}",
                e.sample,
                ch.prn,
                ch.segment,
                ch.sample,
                ch.nh20,
                ch.cn0_dbhz,
                ch.doppler_hz,
                ch.symbols,
                ch.frames,
                ch.health.map(|v| v.to_string()).unwrap_or_default(),
                ch.ephemeris,
                ch.code_time.map(|t| t.week.to_string()).unwrap_or_default(),
                ch.code_time.map(|t| t.sow.to_string()).unwrap_or_default(),
                ch.pseudorange_m.map(|v| v.to_string()).unwrap_or_default()
            )?;
        }
        if let Some(p) = &e.solution {
            writeln!(
                buf,
                "{},fix,{},{},{},{},{},{}",
                e.sample,
                p.ecef[0],
                p.ecef[1],
                p.ecef[2],
                p.clock_bias_s,
                p.n_sats,
                p.residual_rms_m
            )?;
        }
        for ev in &e.events {
            match ev {
                Event::Symbol {
                    sample,
                    prn,
                    segment,
                    soft,
                } => writeln!(buf, "{},symbol,{prn},{segment},{sample},{soft}", e.sample)?,
                Event::Frame(f) => writeln!(
                    buf,
                    "{},frame,{},{},{},{},{}",
                    e.sample,
                    f.prn,
                    f.start_sample,
                    f.message_type,
                    f.next_tow_s,
                    f.bits
                        .iter()
                        .map(|b| char::from(b'0' + b))
                        .collect::<String>()
                )?,
                Event::Prompt(p) => writeln!(
                    buf,
                    "{},prompt,{},{},{},{},{},{},{},{}",
                    e.sample,
                    p.prn,
                    p.segment,
                    p.sample,
                    p.nh20,
                    p.doppler_hz,
                    p.cn0_dbhz,
                    p.coherent,
                    p.soft
                )?,
                Event::Lock {
                    sample,
                    prn,
                    segment,
                } => writeln!(buf, "{},lock,{prn},{segment},{sample}", e.sample)?,
                Event::Loss { sample, prn } => writeln!(buf, "{},loss,{prn},{sample}", e.sample)?,
                Event::Search { sample, peak: p } => writeln!(
                    buf,
                    "{},search,{},{sample},{},{},{}",
                    e.sample, p.prn, p.delay, p.hz, p.ratio
                )?,
            }
        }
        self.failed = false;
        self.push(e.sample, &buf.0)
    }
    /// Call only after successful EOF. Dropping a writer never commits a run.
    pub fn finish(mut self, expected: u64) -> io::Result<()> {
        if self.failed || self.last != expected || expected == 0 {
            return Err(invalid());
        }
        self.close_segment()?;
        self.data.flush()?;
        self.index.flush()?;
        self.data.get_ref().sync_all()?;
        self.index.get_ref().sync_all()?;
        // Verify what reached disk before publishing. Read costs for later
        // visits are independent of this one-time sequential pass.
        Reader::files(
            &self.dir,
            self.span,
            self.last,
            self.offset,
            Some(self.nonce),
            self.step,
            self.rate,
        )?
        .verify()?;
        #[cfg(unix)]
        sync_directory(&self.dir)?;
        // Exclusive creation reserves the name, not the commit. A reader
        // requires the exact seal length and a valid trailing CRC. Never retry
        // by truncating or replacing a competing or interrupted marker.
        let mut f = File::create_new(self.dir.join("complete"))?;
        let magic = if self.step == STEP && self.rate == FS {
            V2
        } else {
            V3
        };
        let fields = [
            u64::from_le_bytes(*magic),
            self.span,
            self.last,
            self.offset,
            self.nonce,
            self.step,
            self.rate,
        ];
        let fields = &fields[..if magic == V2 { 5 } else { 7 }];
        write_words(&mut f, fields)?;
        f.sync_all()?;
        // Publication occurs when the checksum is fully visible. A later
        // sync error means durability is unknown, not permission to overwrite.
        write_words(&mut f, &[checksum(fields)])?;
        f.sync_all()?;
        #[cfg(unix)]
        sync_directory(&self.dir)?;
        Ok(())
    }
}

#[cfg(unix)]
fn sync_directory(dir: &Path) -> io::Result<()> {
    // Some removable filesystems reject fsync on a directory descriptor.
    // Regular file syncs are always mandatory.
    match File::open(dir)?.sync_all() {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
            ) =>
        {
            Ok(())
        }
        other => other,
    }
}

pub struct Reader {
    index: BufReader<File>,
    data: BufReader<File>,
    span: u64,
    step: u64,
    rate: u64,
    last: u64,
    size: u64,
    nonce: Option<u64>,
}
#[derive(Clone, Copy)]
struct Segment {
    begin: u64,
    end: u64,
    first: u64,
    last: u64,
    digest: u64,
}
impl Reader {
    /// Open a committed archive and check its envelope and terminal index.
    /// This is deliberately not a full data scan. For V01 the records have
    /// no integrity tags, so even `verify` can check structure only.
    pub fn open(dir: &Path) -> io::Result<Self> {
        let mut f = File::open(dir.join("complete"))?;
        let mut magic = [0; 8];
        f.read_exact(&mut magic)?;
        let (span, last, size) = (word(&mut f)?, word(&mut f)?, word(&mut f)?);
        let (nonce, step, rate) = match (&magic, f.metadata()?.len()) {
            (b"GNSL5V01", 32) => (None, STEP, FS),
            (V2, 48) | (V3, 64) => {
                let id = word(&mut f)?;
                let step = if &magic == V3 { word(&mut f)? } else { STEP };
                let rate = if &magic == V3 { word(&mut f)? } else { FS };
                let fields = [u64::from_le_bytes(magic), span, last, size, id, step, rate];
                if (&magic == V3 && step == STEP && rate == FS)
                    || word(&mut f)? != checksum(&fields[..if &magic == V2 { 5 } else { 7 }])
                {
                    return Err(invalid());
                }
                (Some(id), step, rate)
            }
            _ => return Err(invalid()),
        };
        Self::files(dir, span, last, size, nonce, step, rate)
    }
    fn files(
        dir: &Path,
        span: u64,
        last: u64,
        size: u64,
        nonce: Option<u64>,
        step: u64,
        rate: u64,
    ) -> io::Result<Self> {
        if !valid_step(step, rate)
            || span < step
            || last == 0
            || size < 17
            || size > i64::MAX as u64
        {
            return Err(invalid());
        }
        let mut reader = Self {
            index: BufReader::new(File::open(dir.join("offsets"))?),
            data: BufReader::new(File::open(dir.join("records"))?),
            span,
            step,
            rate,
            last,
            size,
            nonce,
        };
        reader.lengths()?;
        let tail = reader.entry((last - 1) / span)?;
        if tail.end != size || (nonce.is_some() && tail.last != last) {
            return Err(invalid());
        }
        Ok(reader)
    }
    fn lengths(&self) -> io::Result<()> {
        let bytes = self
            .last
            .div_ceil(self.span)
            .checked_mul(if self.nonce.is_some() { ENTRY } else { 8 })
            .ok_or_else(invalid)?;
        if self.index.get_ref().metadata()?.len() != bytes
            || self.data.get_ref().metadata()?.len() != self.size
        {
            return Err(invalid());
        }
        Ok(())
    }
    fn entry(&mut self, i: u64) -> io::Result<Segment> {
        let s = if let Some(nonce) = self.nonce {
            self.index.seek(SeekFrom::Start(i * ENTRY))?;
            let r = &mut self.index;
            let (begin, end, first, last, digest) =
                (word(r)?, word(r)?, word(r)?, word(r)?, word(r)?);
            if word(r)? != checksum(&[nonce, self.span, i, begin, end, first, last, digest])
                || first == 0
                || first > last
                || last > self.last
                || (first - 1) / self.span != i
                || (last - 1) / self.span != i
            {
                return Err(invalid());
            }
            Segment {
                begin,
                end,
                first,
                last,
                digest,
            }
        } else {
            self.index.seek(SeekFrom::Start(i.saturating_sub(1) * 8))?;
            let begin = if i == 0 { 0 } else { word(&mut self.index)? };
            Segment {
                begin,
                end: word(&mut self.index)?,
                first: 0,
                last: 0,
                digest: 0,
            }
        };
        if s.begin >= s.end
            || s.end > self.size
            || (i == 0) != (s.begin == 0)
            || (i == (self.last - 1) / self.span) != (s.end == self.size)
        {
            return Err(invalid());
        }
        Ok(s)
    }
    pub fn samples(&self) -> u64 {
        self.last
    }
    pub fn step(&self) -> u64 {
        self.step
    }
    pub fn rate(&self) -> u64 {
        self.rate
    }
    fn valid_next(&self, prev: u64, next: u64) -> bool {
        next > prev
            && next - prev <= self.step
            && next <= self.last
            && ((self.step == STEP && self.rate == FS)
                || (prev.is_multiple_of(self.step)
                    && (next == self.last || next.is_multiple_of(self.step))))
    }
    /// Full sequential integrity check, including segments outside any viewport.
    pub fn verify(&mut self) -> io::Result<()> {
        self.lengths()?;
        self.scan(0, self.last, None)
    }
    /// Query (from, through] in file samples. Validate every touched segment
    /// and its boundaries before emitting anything. A successful visit makes no
    /// integrity claim about distant segments. Use `verify` for that purpose.
    pub fn visit(
        &mut self,
        from: u64,
        through: u64,
        mut emit: impl FnMut(u64, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        if from >= through || through > self.last {
            return Err(invalid());
        }
        self.lengths()?;
        self.scan(from, through, None)?;
        self.scan(from, through, Some(&mut emit))
    }
    fn scan(&mut self, from: u64, through: u64, mut emit: Option<&mut Sink<'_>>) -> io::Result<()> {
        let last = (self.last - 1) / self.span;
        let (mut start, mut stop) = (from / self.span, (through - 1) / self.span);
        // V01 lacks sample bounds. Walk one neighboring segment on each
        // side to prove the requested offsets actually separate segments.
        if self.nonce.is_none() {
            start = start.saturating_sub(1);
            stop = (stop + 1).min(last);
        }
        let mut pos = 0;
        let mut prev = start * self.span;
        if start > 0 {
            let left = self.entry(start - 1)?;
            pos = left.end;
            if self.nonce.is_some() {
                prev = left.last;
            }
        }
        self.data.seek(SeekFrom::Start(pos))?;
        let mut buf = Vec::new();
        for i in start..=stop {
            let s = self.entry(i)?;
            if s.begin != pos {
                return Err(invalid());
            }
            let mut digest = 0;
            while pos < s.end {
                if s.end - pos < 17 {
                    return Err(invalid());
                }
                let t = word(&mut self.data)?;
                let len = word(&mut self.data)?;
                if !self.valid_next(prev, t)
                    || (t - 1) / self.span != i
                    || !(1..=LIMIT as u64).contains(&len)
                    || len > s.end - pos - 16
                    || (self.nonce.is_some() && pos == s.begin && t != s.first)
                {
                    return Err(invalid());
                }
                buf.resize(len as usize, 0);
                self.data.read_exact(&mut buf)?;
                if self.nonce.is_some() {
                    digest = record_crc(digest, t, &buf);
                }
                if t > from && t <= through {
                    if let Some(f) = &mut emit {
                        f(t, &buf)?;
                    }
                }
                pos += 16 + len;
                prev = t;
            }
            if self.nonce.is_some() && (digest != s.digest || prev != s.last) {
                return Err(invalid());
            }
        }
        if stop == last {
            if prev != self.last || pos != self.size {
                return Err(invalid());
            }
        } else {
            let right = self.entry(stop + 1)?;
            let next = word(&mut self.data)?;
            if right.begin != pos
                || !self.valid_next(prev, next)
                || (next - 1) / self.span != stop + 1
                || (self.nonce.is_some() && next != right.first)
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}
type Sink<'a> = dyn FnMut(u64, &[u8]) -> io::Result<()> + 'a;
