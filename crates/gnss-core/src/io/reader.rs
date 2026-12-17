//! IQ file reader for SDR sample files.
//!
//! Supports common formats:
//! - `i8`: int8 interleaved I/Q (RTL-SDR, HackRF default)
//! - `i16`: int16 interleaved I/Q (GNSS-SDR test dataset, USRP)

use num_complex::Complex;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::{Duration, Instant};

/// Supported IQ sample formats.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IqFormat {
    /// int8 I/Q interleaved: I0, Q0, I1, Q1, ...
    Int8,
    /// int16 I/Q interleaved (little-endian)
    Int16,
}

/// IQ file reader.
pub struct IqReader {
    timing: Option<(Duration, Duration)>,
    reader: BufReader<File>,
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
        let file = File::open(path)?;
        let file_size = file.metadata()?.len();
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

    /// Number of complex samples in the file.
    pub fn total_samples(&self) -> u64 {
        let bytes_per_sample = match self.format {
            IqFormat::Int8 => 2,
            IqFormat::Int16 => 4,
        };
        self.file_size / bytes_per_sample
    }

    /// Read up to `count` complex samples into the provided buffer.
    /// Returns the actual number of samples read.
    pub fn read(&mut self, buffer: &mut [Complex<f64>], count: usize) -> std::io::Result<usize> {
        let n = count.min(buffer.len());
        match self.format {
            IqFormat::Int8 => self.read_int8(buffer, n),
            IqFormat::Int16 => self.read_int16(buffer, n),
        }
    }

    /// Seek to a specific sample index.
    pub fn seek_to_sample(&mut self, sample_index: u64) -> std::io::Result<()> {
        let bytes_per_sample = match self.format {
            IqFormat::Int8 => 2,
            IqFormat::Int16 => 4,
        };
        let byte_offset = sample_index * bytes_per_sample;
        use std::io::Seek;
        self.reader.seek(std::io::SeekFrom::Start(byte_offset))?;
        self.bytes_read = byte_offset;
        Ok(())
    }

    fn read_int8(&mut self, buffer: &mut [Complex<f64>], n: usize) -> std::io::Result<usize> {
        let bytes = self.read_raw(n * 2)?;
        let start = self.timing.map(|_| Instant::now());
        let samples_read = bytes / 2;
        for (sample, iq) in buffer
            .iter_mut()
            .zip(self.raw_buffer[..bytes].as_chunks::<2>().0)
        {
            *sample = Complex::new(iq[0] as i8 as f64, iq[1] as i8 as f64);
        }
        if let (Some((_, convert)), Some(start)) = (&mut self.timing, start) {
            *convert += start.elapsed();
        }
        self.bytes_read += bytes as u64;
        Ok(samples_read)
    }

    fn read_int16(&mut self, buffer: &mut [Complex<f64>], n: usize) -> std::io::Result<usize> {
        let bytes = self.read_raw(n * 4)?;
        let start = self.timing.map(|_| Instant::now());
        let samples_read = bytes / 4;
        for (sample, iq) in buffer
            .iter_mut()
            .zip(self.raw_buffer[..bytes].as_chunks::<4>().0)
        {
            let i_val = i16::from_le_bytes([iq[0], iq[1]]);
            let q_val = i16::from_le_bytes([iq[2], iq[3]]);
            *sample = Complex::new(i_val as f64, q_val as f64);
        }
        if let (Some((_, convert)), Some(start)) = (&mut self.timing, start) {
            *convert += start.elapsed();
        }
        self.bytes_read += bytes as u64;
        Ok(samples_read)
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
