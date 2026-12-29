//! LabSat 4 single-channel, signed 8-bit I/Q. A packed word stores four
//! chronological pairs in reverse byte order. Exported `.dat` is already IQ.
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

pub const MISSING: &str = "Select one matching INI beside the .LS4 file, with the same base name.";
pub const UNSUPPORTED: &str =
    "Unsupported LabSat 4 input layout. Expected one channel of signed Int8 I/Q.";
pub const TRUNCATED: &str =
    "Check the .LS4 length against the INI duration and restore complete 8-byte blocks.";
pub const CONFLICT: &str =
    "Recording settings conflict with .LS4 metadata. Reselect the file and check its INI.";

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[derive(Clone, Copy, Debug)]
pub struct LabSat4 {
    pub sample_rate_hz: u64,
    pub center_hz: u64,
    expected_bytes: Option<u64>,
}

impl LabSat4 {
    pub fn packed(path: &Path) -> bool {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ls4"))
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.trim_start_matches('\u{feff}').trim_start().lines();
        if !lines
            .next()?
            .trim()
            .eq_ignore_ascii_case("#LS4 config file")
        {
            return None;
        }
        let mut fields = BTreeMap::new();
        let mut section = String::new();
        for line in lines.map(str::trim) {
            if line.starts_with('[') {
                section = line.to_ascii_uppercase();
            } else if let Some((key, value)) = line.split_once('=') {
                let key = key.trim().to_ascii_uppercase();
                let expected = match key.as_str() {
                    "OP_MODE" | "CHN" | "QUA" | "QUAN_A" | "SFT" | "SMP_OFFSET" | "BW_DIV_A"
                    | "SMP" => "[CONFIG]",
                    "CFA" | "BUF_SIZE_A" => "[CHANNEL A]",
                    "BUF_SIZE_B" => "[CHANNEL B]",
                    "BUF_SIZE_C" => "[CHANNEL C]",
                    "DURATION" => "[NOTES]",
                    _ => continue,
                };
                if section != expected || fields.insert(key, value.trim()).is_some() {
                    return None;
                }
            }
        }
        let number = |key: &str| fields.get(key)?.parse::<u64>().ok();
        if !fields.get("OP_MODE")?.eq_ignore_ascii_case("LS4")
            || [
                ("CHN", 1),
                ("QUA", 8),
                ("QUAN_A", 8),
                ("SFT", 16),
                ("SMP_OFFSET", 0),
                ("BW_DIV_A", 1),
            ]
            .into_iter()
            .any(|(key, n)| number(key) != Some(n))
            || number("BUF_SIZE_A")? == 0
            || ["BUF_SIZE_B", "BUF_SIZE_C"]
                .iter()
                .any(|&key| fields.contains_key(key) && number(key) != Some(0))
        {
            return None;
        }
        let sample_rate_hz = number("SMP")?;
        let center_hz = number("CFA")?;
        let expected_bytes = if let Some(duration) = fields.get("DURATION") {
            let seconds: f64 = duration.trim_end_matches('s').trim().parse().ok()?;
            let samples = seconds * sample_rate_hz as f64;
            if !samples.is_finite() || samples <= 0.0 {
                return None;
            }
            Some((samples.round() as u64).checked_mul(2)?)
        } else {
            None
        };
        (center_hz > 0 && sample_rate_hz > 0).then_some(Self {
            sample_rate_hz,
            center_hz,
            expected_bytes,
        })
    }

    /// Native files never inherit metadata from another recording in the directory.
    pub fn inspect(path: &Path) -> io::Result<Self> {
        Self::inspect_with_ini(path).map(|(layout, _)| layout)
    }

    /// Return the same validated sidecar for optional recording metadata.
    pub fn inspect_with_ini(path: &Path) -> io::Result<(Self, String)> {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let stem = path.file_stem().ok_or_else(|| invalid(MISSING))?;
        let mut sidecar = None;
        for entry in fs::read_dir(dir)? {
            let p = entry?.path();
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini"))
                && p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(stem))
                && sidecar.replace(p).is_some()
            {
                return Err(invalid(MISSING));
            }
        }
        let ini = sidecar.ok_or_else(|| invalid(MISSING))?;
        let meta = ini.metadata()?;
        if !meta.is_file() || meta.len() > 1024 * 1024 {
            return Err(invalid(MISSING));
        }
        let mut text = String::new();
        File::open(ini)?
            .take(1024 * 1024 + 1)
            .read_to_string(&mut text)
            .map_err(|_| invalid(MISSING))?;
        let layout = Self::parse(&text).ok_or_else(|| invalid(UNSUPPORTED))?;
        let data = path.metadata()?;
        if !data.is_file()
            || data.len() == 0
            || !data.len().is_multiple_of(8)
            || layout.expected_bytes.is_some_and(|size| size != data.len())
        {
            return Err(invalid(TRUNCATED));
        }
        Ok((layout, text))
    }
}

/// A seekable stream of logical IQ bytes. Only one partial word is retained.
pub struct Recording {
    file: File,
    size: u64,
    packed: bool,
    pos: u64,
    word: [u8; 8],
}

impl Recording {
    /// Read chronological bytes after the caller has checked the selected
    /// signal's carrier, sample rate and IF against the recording metadata.
    pub fn open(path: &Path, packed: bool) -> io::Result<Self> {
        if packed != LabSat4::packed(path) {
            return Err(invalid(CONFLICT));
        }
        if packed {
            LabSat4::inspect(path)?;
        }
        Self::from_file(path, packed)
    }

    fn from_file(path: &Path, packed: bool) -> io::Result<Self> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            file,
            size,
            packed,
            pos: 0,
            word: [0; 8],
        })
    }

    /// Native zero-IF path used by legacy callers and the CM preview.
    pub fn cnav(path: &Path, l5: bool) -> io::Result<Self> {
        let packed = LabSat4::packed(path);
        if packed {
            let layout = LabSat4::inspect(path)?;
            let expected = if l5 {
                (crate::l5::FS, 1_176_450_000)
            } else {
                (crate::l2cm::SAMPLE_RATE, 1_227_600_000)
            };
            if (layout.sample_rate_hz, layout.center_hz) != expected {
                return Err(invalid(CONFLICT));
            }
        }
        Self::from_file(path, packed)
    }

    pub fn byte_len(&self) -> u64 {
        self.size
    }
}

impl Read for Recording {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if !self.packed {
            return self.file.read(dst);
        }
        let n = (dst.len() as u64).min(self.size.saturating_sub(self.pos)) as usize;
        if n == 0 {
            return Ok(0);
        }
        let offset = self.pos as usize % 8;
        let copied = if offset == 0 && n >= 8 {
            let bytes = n / 8 * 8;
            self.file.read_exact(&mut dst[..bytes])?;
            for block in dst[..bytes].as_chunks_mut::<8>().0 {
                block.reverse();
            }
            bytes
        } else {
            if offset == 0 {
                self.file.read_exact(&mut self.word)?;
                self.word.reverse();
            }
            let bytes = n.min(8 - offset);
            dst[..bytes].copy_from_slice(&self.word[offset..offset + bytes]);
            bytes
        };
        self.pos += copied as u64;
        Ok(copied)
    }
}

impl Seek for Recording {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        if !self.packed {
            return self.file.seek(from);
        }
        let pos = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.size.checked_add_signed(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        self.file.seek(SeekFrom::Start(pos - pos % 8))?;
        if pos < self.size && pos % 8 != 0 {
            self.file.read_exact(&mut self.word)?;
            self.word.reverse();
        }
        self.pos = pos;
        Ok(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::{IqFormat, IqReader};
    use num_complex::Complex;

    const INI: &str = "#LS4 config file\n[config]\nOP_MODE=LS4\nCHN=1\nQUA=8\nQUAN_A=8\nSFT=16\nSMP=5000000\nSMP_OFFSET=0\nBW_DIV_A=1\n[channel A]\nCFA=1575420000\nBUF_SIZE_A=8\n";

    #[test]
    fn unpack_signed_pairs_cross_words_and_seek_to_any_byte() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("ls4-{}", fastrand::u64(..)));
        fs::create_dir(&dir)?;
        let path = dir.join("iq.Ls4");
        let bytes = [7, 6, 5, 4, 3, 2, 255, 128, 15, 14, 13, 12, 11, 10, 9, 8];
        let expected = [128, 255, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        fs::write(&path, bytes)?;
        assert!(Recording::open(&path, true).is_err());
        fs::write(dir.join("IQ.INI"), INI)?;
        assert!(Recording::open(&path, false).is_err());
        assert!(Recording::cnav(&path, false).is_err());
        let mut file = Recording::open(&path, true)?;
        for i in 0..=16 {
            for step in 1..=17 {
                file.seek(SeekFrom::Start(i as u64))?;
                let mut actual = [0; 16];
                for chunk in actual[i..].chunks_mut(step) {
                    file.read_exact(chunk)?;
                }
                assert_eq!(&actual[i..], &expected[i..]);
                assert_eq!(file.read(&mut actual)?, 0);
            }
        }
        assert_eq!(file.seek(SeekFrom::End(-7))?, 9);
        assert_eq!(file.seek(SeekFrom::Current(-3))?, 6);
        let mut word = [0; 4];
        file.read_exact(&mut word)?;
        assert_eq!(word, [6, 7, 8, 9]);
        let mut reader = IqReader::open(&path, IqFormat::Ls4Int8)?;
        let mut pairs = [Complex::default(); 5];
        assert_eq!(reader.total_samples(), 8);
        assert_eq!(reader.read(&mut pairs, 3)?, 3);
        assert_eq!(pairs[0], Complex::new(-128., -1.));
        reader.seek_to_sample(3)?;
        assert_eq!(reader.read(&mut pairs, 5)?, 5);
        assert_eq!(pairs[0], Complex::new(6., 7.));
        assert_eq!(pairs[4], Complex::new(14., 15.));
        assert_eq!(reader.read(&mut pairs, 1)?, 0);
        assert_eq!(fs::read(&path)?, bytes);
        drop(reader);
        drop(file);
        let raw = path.with_extension("dat");
        fs::write(&raw, bytes)?;
        let mut unchanged = Vec::new();
        Recording::open(&raw, false)?.read_to_end(&mut unchanged)?;
        assert_eq!(unchanged, bytes);
        for n in [0, 2, 7, 10, 15] {
            fs::write(&path, &bytes[..n])?;
            assert_eq!(LabSat4::inspect(&path).unwrap_err().to_string(), TRUNCATED);
        }
        fs::write(&path, bytes)?;
        fs::write(dir.join("IQ.INI"), format!("{INI}[notes]\nDuration=1.0 s"))?;
        assert_eq!(LabSat4::inspect(&path).unwrap_err().to_string(), TRUNCATED);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn reject_conflicting_or_malformed_fields() {
        for bad in [
            "CHN=2",
            "SMP=0",
            "SFT=8",
            "QUA=4",
            "SMP_OFFSET=1",
            "BW_DIV_A=2",
        ] {
            let key = bad.split_once('=').unwrap().0;
            let original = INI
                .lines()
                .find(|v| v.split_once('=').is_some_and(|(k, _)| k == key))
                .unwrap();
            assert!(LabSat4::parse(&INI.replace(original, bad)).is_none());
            assert!(
                LabSat4::parse(&INI.replace(original, &format!("{original}\n{bad}"))).is_none()
            );
        }
    }
}
