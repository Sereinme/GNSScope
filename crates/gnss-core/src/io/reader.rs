//! Streaming reader for signed interleaved I/Q and real-only SDR recordings.

use super::labsat::Recording;
use num_complex::Complex;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::{Duration, Instant};

/// One sample is one time step, regardless of the number of stored components.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IqFormat {
    /// int8 I/Q interleaved: I0, Q0, I1, Q1, ...
    Int8,
    /// int16 I/Q interleaved (little-endian)
    Int16,
    /// Signed 8-bit real samples: I0, I1, I2, ...
    RealInt8,
    /// Signed little-endian 16-bit real samples.
    RealInt16,
    /// Native LabSat 4, one signed 8-bit IQ channel per 64-bit word stream.
    Ls4Int8,
}

impl IqFormat {
    pub const fn bytes_per_sample(self) -> u64 {
        match self {
            Self::RealInt8 => 1,
            Self::Int8 | Self::RealInt16 | Self::Ls4Int8 => 2,
            Self::Int16 => 4,
        }
    }

    pub const fn is_real(self) -> bool {
        matches!(self, Self::RealInt8 | Self::RealInt16)
    }

    pub const fn is_iq8(self) -> bool {
        matches!(self, Self::Int8 | Self::Ls4Int8)
    }

    pub const fn is_int16(self) -> bool {
        matches!(self, Self::Int16 | Self::RealInt16)
    }

    pub const fn full_scale(self) -> f64 {
        if self.is_int16() {
            32_768.0
        } else {
            128.0
        }
    }

    pub const fn with_real(self, real: bool) -> Self {
        match (self.is_int16(), real) {
            (false, false) => Self::Int8,
            (true, false) => Self::Int16,
            (false, true) => Self::RealInt8,
            (true, true) => Self::RealInt16,
        }
    }
}

/// IQ file reader.
pub struct IqReader {
    timing: Option<(Duration, Duration)>,
    reader: BufReader<Recording>,
    format: IqFormat,
    raw_buffer: Vec<u8>,
    /// Total file size in bytes
    file_size: u64,
    /// Bytes consumed so far
    bytes_read: u64,
}

impl IqReader {
    /// Open an IQ file.
    pub fn open(path: impl AsRef<Path>, format: IqFormat) -> std::io::Result<Self> {
        let file = Recording::open(path.as_ref(), format == IqFormat::Ls4Int8)?;
        let file_size = file.byte_len();
        if format.is_real() && !file_size.is_multiple_of(format.bytes_per_sample()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Incomplete real sample at end of recording",
            ));
        }
        Ok(Self {
            timing: None,
            reader: BufReader::with_capacity(256 * 1024, file),
            format,
            raw_buffer: Vec::new(),
            file_size,
            bytes_read: 0,
        })
    }

    /// Reset and enable cumulative raw read (including scratch resize) and conversion timings.
    pub fn enable_timing(&mut self) {
        self.timing = Some(Default::default());
    }

    pub fn timing(&self) -> Option<(Duration, Duration)> {
        self.timing
    }

    /// Number of complete sample times in the file.
    pub fn total_samples(&self) -> u64 {
        self.file_size / self.format.bytes_per_sample()
    }

    /// Read up to `count` samples. Real recordings enter the complex carrier
    /// mixer as (I, 0) at the original rate. No Q observation is reconstructed.
    pub fn read(&mut self, buffer: &mut [Complex<f64>], count: usize) -> std::io::Result<usize> {
        let n = count.min(buffer.len());
        let width = self.format.bytes_per_sample() as usize;
        let bytes = self.read_raw(n * width)?;
        if self.format.is_real() && !bytes.is_multiple_of(width) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "Recording ended mid-sample",
            ));
        }
        let start = self.timing.map(|_| Instant::now());
        let raw = &self.raw_buffer[..bytes];
        match self.format {
            IqFormat::Int8 | IqFormat::Ls4Int8 => {
                for (sample, &[i, q]) in buffer.iter_mut().zip(raw.as_chunks::<2>().0) {
                    *sample = Complex::new(i as i8 as f64, q as i8 as f64);
                }
            }
            IqFormat::Int16 => {
                for (sample, &[a, b, c, d]) in buffer.iter_mut().zip(raw.as_chunks::<4>().0) {
                    *sample = Complex::new(
                        i16::from_le_bytes([a, b]) as f64,
                        i16::from_le_bytes([c, d]) as f64,
                    );
                }
            }
            IqFormat::RealInt8 => {
                for (sample, &i) in buffer.iter_mut().zip(raw) {
                    *sample = Complex::new(i as i8 as f64, 0.0);
                }
            }
            IqFormat::RealInt16 => {
                for (sample, &i) in buffer.iter_mut().zip(raw.as_chunks::<2>().0) {
                    *sample = Complex::new(i16::from_le_bytes(i) as f64, 0.0);
                }
            }
        }
        if let (Some((_, convert)), Some(start)) = (&mut self.timing, start) {
            *convert += start.elapsed();
        }
        self.bytes_read += bytes as u64;
        Ok(bytes / width)
    }

    /// Seek to a specific sample index.
    pub fn seek_to_sample(&mut self, sample_index: u64) -> std::io::Result<()> {
        let byte_offset = sample_index
            .checked_mul(self.format.bytes_per_sample())
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "Sample offset overflow")
            })?;
        use std::io::Seek;
        self.reader.seek(std::io::SeekFrom::Start(byte_offset))?;
        self.bytes_read = byte_offset;
        Ok(())
    }

    fn read_raw(&mut self, byte_count: usize) -> std::io::Result<usize> {
        let start = self.timing.map(|_| Instant::now());
        self.raw_buffer.resize(byte_count, 0);
        let mut bytes_read = 0;
        while bytes_read < byte_count {
            let read = self
                .reader
                .read(&mut self.raw_buffer[bytes_read..byte_count])?;
            if read == 0 {
                break;
            }
            bytes_read += read;
        }
        if let (Some((read, _)), Some(start)) = (&mut self.timing, start) {
            *read += start.elapsed();
        }
        Ok(bytes_read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn real_samples_keep_sign_byte_order_and_sample_offsets() {
        let path = std::env::temp_dir().join(format!(
            "gnsscope-real-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        for (format, bytes, expected) in [
            (
                IqFormat::RealInt8,
                &[128, 0, 127, 255, 3][..],
                [-128., 0., 127., -1., 3.],
            ),
            (
                IqFormat::RealInt16,
                &[0, 128, 0, 0, 255, 127, 255, 255, 2, 1][..],
                [-32768., 0., 32767., -1., 258.],
            ),
        ] {
            File::create_new(&path).unwrap().write_all(bytes).unwrap();
            let mut reader = IqReader::open(&path, format).unwrap();
            assert_eq!(reader.total_samples(), 5);
            let mut block = [Complex::new(42., 9.); 3];
            assert_eq!(reader.read(&mut block, 8).unwrap(), 3);
            assert_eq!(&block, &expected.map(|i| Complex::new(i, 0.))[..3]);
            assert_eq!(reader.read(&mut block, 3).unwrap(), 2);
            assert_eq!(&block[..2], &expected.map(|i| Complex::new(i, 0.))[3..]);
            assert_eq!(reader.read(&mut block, 1).unwrap(), 0);
            reader.seek_to_sample(2).unwrap();
            assert_eq!(reader.read(&mut block, 1).unwrap(), 1);
            assert_eq!(block[0], Complex::new(expected[2], 0.));
            drop(reader);
            if format == IqFormat::RealInt8 {
                assert!(
                    matches!(IqReader::open(&path, IqFormat::RealInt16), Err(e) if e.kind() == std::io::ErrorKind::InvalidData)
                );
            }
            std::fs::remove_file(&path).unwrap();
        }
    }
}
