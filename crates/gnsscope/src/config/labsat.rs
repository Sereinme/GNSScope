use super::{
    Draft, Field, IqFormat, RecordingTime, SAMPLE_RATE_KSPS, Settings, Signal, TextEdit, WeekMode,
};
use gnss_core::io::labsat::{self, LabSat4};
use std::{fs, path::Path};

const GPS_L1_HZ: f64 = 1_575_420_000.0;
const B1I_HZ: f64 = 1_561_098_000.0;
const GPS_L2_HZ: u64 = 1_227_600_000;
const GPS_L5_HZ: u64 = 1_176_450_000;

fn recording_size(path: &Path) -> Result<u64, String> {
    match path.metadata() {
        Ok(info) if info.is_file() => Ok(info.len()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err("File not found. Use “Change file”.".into())
        }
        _ => Err("File is unavailable. Choose a readable recording.".into()),
    }
}

/// One filesystem observation. Applying it to the editor and rendering the
/// recording check must not open the directory or read the INI again.
#[derive(PartialEq)]
pub(crate) struct RecordingInfo {
    size: Result<u64, String>,
    metadata: Option<Metadata>,
    time: Option<RecordingTime>,
}

impl RecordingInfo {
    pub(crate) fn read(path: &Path) -> Self {
        let size = recording_size(path);
        let (metadata, time) = if size.is_ok() {
            Metadata::adjacent(path).unwrap_or_default()
        } else {
            (None, None)
        };
        Self {
            size,
            metadata,
            time,
        }
    }

    pub(crate) fn refresh(path: &Path) -> Self {
        // Only native LS4 files need a fresh layout check for the size readout.
        // Ordinary INIs are applied on selection/reset, then rechecked on submit.
        if LabSat4::packed(path) {
            return Self::read(path);
        }
        Self {
            size: recording_size(path),
            metadata: None,
            time: None,
        }
    }

    pub(crate) fn validate(
        &self,
        path: &Path,
        settings: Settings,
        format: IqFormat,
    ) -> Result<(), String> {
        let size = self.size.clone()?;
        let mut draft = Draft::new(settings, format);
        draft.bind_info(self);
        if let Some(error) = draft.input_error() {
            return Err(error);
        }
        if settings.l1ca()
            && settings.week_mode() == WeekMode::Auto
            && draft.detected_time != settings.recording_time
        {
            return Err(
                "Recording time changed. Reselect the recording to refresh its INI.".into(),
            );
        }
        draft.check_recording(path, settings, size, self)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Input {
    rate: usize,
    offset: f64,
    position: Option<[f64; 3]>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Metadata {
    LabSat3w(Input),
    Ls4(Option<Ls4Input>),
    InvalidPacked(&'static str),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Ls4Input {
    sample_rate_hz: u64,
    center_hz: u64,
    packed: bool,
}

impl Ls4Input {
    fn offset(self, signal: Signal) -> Option<f64> {
        let carrier = match signal {
            Signal::L2c => GPS_L2_HZ as f64,
            Signal::L5 => GPS_L5_HZ as f64,
            Signal::B1i => B1I_HZ,
            _ => return self.l1_offset(),
        };
        let hz = carrier - self.center_hz as f64;
        (hz.abs() < self.sample_rate_hz as f64 / 2.).then_some(hz)
    }
    fn from_layout(layout: LabSat4, packed: bool) -> Self {
        Self {
            sample_rate_hz: layout.sample_rate_hz,
            center_hz: layout.center_hz,
            packed,
        }
    }

    fn rate_text(self) -> String {
        let ksps = self.sample_rate_hz / 1000;
        let remainder = self.sample_rate_hz % 1000;
        if remainder == 0 {
            ksps.to_string()
        } else {
            format!("{ksps}.{remainder:03}")
                .trim_end_matches('0')
                .into()
        }
    }

    fn l1_offset(self) -> Option<f64> {
        let offset = GPS_L1_HZ - self.center_hz as f64;
        (!matches!(self.center_hz, GPS_L2_HZ | GPS_L5_HZ)
            && offset.abs() <= self.sample_rate_hz as f64 / 2.0)
            .then_some(offset)
    }

    fn error(self) -> Option<String> {
        if self.center_hz == GPS_L2_HZ {
            return (self.sample_rate_hz != gnss_core::l2cm::SAMPLE_RATE)
                .then(|| "L2C CM requires signed Int8 IQ, 10.23 Msps and zero IF.".into());
        }
        let mut errors = Vec::new();
        if self.center_hz == GPS_L5_HZ {
            errors.push(
                "This LabSat 4 recording requires GPS L5. Reset the recording settings.".into(),
            );
        } else if self.l1_offset().is_none() {
            errors
                .push("Unsupported LabSat 4 band. The recording does not cover GPS L1 C/A.".into());
        }
        let hz = self.sample_rate_hz;
        if !hz.is_multiple_of(1000)
            || !usize::try_from(hz / 1000).is_ok_and(|rate| SAMPLE_RATE_KSPS.contains(&rate))
        {
            errors.push(format!("Unsupported LabSat 4 sample rate: {hz} Hz. Use a recording sampled at 1023–24000 kSps in whole kSps."));
        }
        (!errors.is_empty()).then(|| errors.join("\n"))
    }
}

fn value<'a>(mut lines: impl Iterator<Item = &'a str>, key: &str) -> Option<&'a str> {
    lines.find_map(|line| {
        let (name, value) = line.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case(key)
            .then_some(value.trim())
    })
}

impl Metadata {
    fn parse(text: &str, is_dat: bool) -> Option<Self> {
        let text = text.trim_start_matches('\u{feff}').trim_start();
        let header = text.lines().next()?.trim_end();
        if header.starts_with("#LABSAT") {
            Self::labsat3w(text).map(Self::LabSat3w)
        } else if is_dat && header.eq_ignore_ascii_case("#LS4 config file") {
            Some(Self::Ls4(
                LabSat4::parse(text).map(|layout| Ls4Input::from_layout(layout, false)),
            ))
        } else {
            None
        }
    }

    fn labsat3w(text: &str) -> Option<Input> {
        let value = |key| value(text.lines(), key);
        if value("CHN")? != "1" || value("QUA")? != "3" {
            return None;
        }
        let hz = value("SMP")?.parse::<f64>().ok()?;
        let offset = GPS_L1_HZ - value("CFA")?.parse::<f64>().ok()?;
        if !SAMPLE_RATE_KSPS.contains(&(hz as usize / 1000))
            || hz % 1000.0 != 0.0
            || !offset.is_finite()
            || offset.abs() > hz / 2.0
        {
            return None;
        }
        let mut lines = text
            .lines()
            .skip_while(|l| !l.trim().eq_ignore_ascii_case("[PVT]"))
            .skip(1);
        let position = (|| {
            let lon = lines.next()?.trim().parse::<f64>().ok()?;
            let lat = lines.next()?.trim().parse::<f64>().ok()?;
            let alt = lines.next()?.trim().parse::<f64>().ok()?;
            (lon.abs() <= 180.0 && lat.abs() <= 90.0 && (-1000.0..=100000.0).contains(&alt))
                .then_some([lat, lon, alt])
        })();
        Some(Input {
            rate: hz as usize / 1000,
            offset,
            position,
        })
    }

    fn adjacent(path: &Path) -> Option<(Option<Self>, Option<RecordingTime>)> {
        if LabSat4::packed(path) {
            return Some(match LabSat4::inspect_with_ini(path) {
                Ok((layout, text)) => (
                    Some(Self::Ls4(Some(Ls4Input::from_layout(layout, true)))),
                    RecordingTime::parse(&text),
                ),
                Err(error) => (
                    Some(Self::InvalidPacked(match error.to_string().as_str() {
                        labsat::TRUNCATED => labsat::TRUNCATED,
                        labsat::UNSUPPORTED => labsat::UNSUPPORTED,
                        _ => labsat::MISSING,
                    })),
                    None,
                ),
            });
        }
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let stem = path.file_stem()?;
        let sidecars: Vec<_> = fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|ini| {
                ini.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
            })
            .collect();
        let mut matches = sidecars.iter().filter(|ini| {
            ini.file_stem()
                .is_some_and(|name| name.eq_ignore_ascii_case(stem))
        });
        if let Some(ini) = matches.next() {
            if matches.next().is_some() {
                return Some((Some(Self::Ls4(None)), None));
            }
            let is_dat = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dat"));
            let text = Self::read_ini(ini)?;
            return Some((Self::parse(&text, is_dat), RecordingTime::parse(&text)));
        }

        // An LS4 header makes the directory ambiguous even if its layout is unsupported.
        let mut legacy = None;
        for ini in sidecars {
            match Self::read_ini(&ini).and_then(|text| Self::parse(&text, true)) {
                Some(Self::Ls4(_) | Self::InvalidPacked(_)) => return None,
                Some(Self::LabSat3w(_)) if legacy.is_some() => return None,
                Some(metadata @ Self::LabSat3w(_)) => legacy = Some(metadata),
                None => {}
            }
        }
        Some((legacy, None))
    }

    fn read_ini(path: &Path) -> Option<String> {
        let info = path.metadata().ok()?;
        if !info.is_file() || info.len() > 1024 * 1024 {
            return None;
        }
        fs::read_to_string(path).ok()
    }
}

impl Draft {
    pub fn allows_signal(&self, signal: Signal) -> bool {
        match self.recording {
            None => true,
            Some(Metadata::Ls4(Some(input))) => match signal {
                Signal::Cm => input.center_hz == GPS_L2_HZ,
                _ => input.offset(signal).is_some(),
            },
            Some(Metadata::LabSat3w(_)) => matches!(signal, Signal::L1 | Signal::L1c),
            _ => false,
        }
    }

    pub(crate) fn bind_info(&mut self, info: &RecordingInfo) {
        self.recording = info.metadata;
        self.detected_time = info.time;
    }

    #[cfg(test)]
    pub fn bind_recording(&mut self, path: &Path) {
        self.bind_info(&RecordingInfo::read(path));
    }

    pub fn select_signal(&mut self, signal: Signal) {
        if signal == self.options.signal {
            return;
        }
        if !self.has_metadata() && self.format != IqFormat::Ls4Int8 {
            self.formats[self.options.signal as usize] = self.format;
        }
        self.swap_editors(self.options.signal);
        self.swap_editors(signal);
        self.options.signal = signal;
        // Research use is an explicit choice within an L5 draft.
        self.options.l5_health_policy = Default::default();
        self.format = if self.format == IqFormat::Ls4Int8 {
            IqFormat::Ls4Int8
        } else if self.has_metadata() || self.options.cm() {
            IqFormat::Int8
        } else {
            self.formats[signal as usize]
        };
        // The status strip falls back to options while an edit is invalid.
        self.options.sample_rate_hz = match signal {
            Signal::L5 => gnss_core::l5::FS as usize,
            Signal::Cm | Signal::L2c => gnss_core::l2cm::SAMPLE_RATE as usize,
            Signal::L1 => 4_000_000,
            Signal::L1c | Signal::B1i => Settings::component_defaults(signal).sample_rate_hz,
        };
        let (rate, offset) = match self.recording {
            Some(Metadata::Ls4(Some(input))) if self.allows_signal(signal) => (
                input.rate_text(),
                input.offset(signal).unwrap_or(0.).to_string(),
            ),
            Some(Metadata::LabSat3w(input)) if self.allows_signal(signal) => {
                (input.rate.to_string(), input.offset.to_string())
            }
            _ if self.options.components()
                || self.options.cnav()
                || (signal == Signal::L1 && self.recording.is_none()) =>
            {
                (
                    self.inputs[Field::Rate as usize].text.clone(),
                    self.inputs[Field::If as usize].text.clone(),
                )
            }
            _ => (self.options.value(Field::Rate), "0".into()),
        };
        self.inputs[Field::Rate as usize] = TextEdit::new(rate.clone());
        self.inputs[Field::If as usize] = TextEdit::new(offset.clone());
        self.auto_input = Some((rate, offset, self.format));
        self.manual_format = false;
    }

    pub fn has_metadata(&self) -> bool {
        self.recording.is_some()
    }

    pub fn validate_file(path: &Path, settings: Settings, format: IqFormat) -> Result<(), String> {
        // A recording can move after the draft was drawn or while the job was queued.
        RecordingInfo::read(path).validate(path, settings, format)
    }

    #[cfg(test)]
    pub fn file_settings(&self, path: Option<&Path>) -> Result<Settings, String> {
        let Some(path) = path else {
            return self.settings();
        };
        self.recording_details(path, &RecordingInfo::refresh(path))
            .map(|(settings, _)| settings)
    }

    pub(crate) fn recording_details(
        &self,
        path: &Path,
        info: &RecordingInfo,
    ) -> Result<(Settings, u64), String> {
        let size = info.size.clone()?;
        let settings = self.settings()?;
        self.check_recording(path, settings, size, info)?;
        Ok((settings, size))
    }

    fn check_recording(
        &self,
        path: &Path,
        settings: Settings,
        size: u64,
        info: &RecordingInfo,
    ) -> Result<(), String> {
        let format = self.format;
        // L1 C/A inputs remain editable. A saved or manually entered value can
        // be valid by itself but incompatible with the selected LabSat export.
        if let Some(Metadata::Ls4(Some(input))) = self.recording
            && settings.l1ca()
            && !input.packed
            && (format != IqFormat::Int8
                || input.sample_rate_hz != settings.sample_rate_hz as u64
                || input.l1_offset() != Some(settings.intermediate_frequency_hz))
        {
            return Err("Encoding, sample rate or IF conflicts with the INI. Reset parameters or change the file.".into());
        }
        if LabSat4::packed(path) != (format == IqFormat::Ls4Int8) {
            return Err(labsat::CONFLICT.into());
        }
        if format == IqFormat::Ls4Int8 {
            let input = match info.metadata {
                Some(Metadata::Ls4(Some(input))) if input.packed => input,
                Some(Metadata::InvalidPacked(message)) => return Err(message.into()),
                _ => return Err(labsat::CONFLICT.into()),
            };
            let carrier = match settings.signal {
                Signal::L1 | Signal::L1c => GPS_L1_HZ,
                Signal::B1i => B1I_HZ,
                Signal::L2c | Signal::Cm => GPS_L2_HZ as f64,
                Signal::L5 => GPS_L5_HZ as f64,
            };
            if input.sample_rate_hz != settings.sample_rate_hz as u64
                || carrier - input.center_hz as f64 != settings.intermediate_frequency_hz
            {
                return Err(labsat::CONFLICT.into());
            }
        }
        // A conventional filename is only a conflict guard, never proof of a signal.
        let name = path.file_name().unwrap_or_default();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
        {
            return Err("Select the IQ recording beside the INI file.".into());
        }
        if (name.eq_ignore_ascii_case("File_L5.dat") && !settings.l5())
            || (name.eq_ignore_ascii_case("File_L2C.dat") && !settings.l2c() && !settings.cm())
            || (name.eq_ignore_ascii_case("File_L1C(A).dat")
                && !matches!(settings.signal, Signal::L1 | Signal::L1c))
        {
            return Err("Check the signal selection against the recording name.".into());
        }
        if settings.cnav() || settings.components() {
            if settings.components() {
                settings.component_config(format)?;
            } else {
                settings.check_cnav(format)?;
            }
            if size == 0 || !size.is_multiple_of(format.bytes_per_sample()) {
                if !format.is_iq8() {
                    return Err("Select a nonempty recording of complete samples.".into());
                }
                return Err(format!(
                    "{} requires a nonempty file of complete IQ pairs.",
                    settings.signal.title()
                ));
            }
        } else if settings.cm() {
            settings.check_cm(format)?;
            if !size.is_multiple_of(2) || size < gnss_core::l2cm::SAMPLE_RATE * 2 * 40 / 1000 {
                return Err("L2C CM needs at least 40 ms of complete IQ pairs.".into());
            }
        } else if format.is_real() && (size == 0 || !size.is_multiple_of(format.bytes_per_sample()))
        {
            return Err("Select a nonempty file of complete real samples.".into());
        }
        Ok(())
    }

    pub fn set_format(&mut self, format: IqFormat) {
        self.format = format;
        self.manual_format = true;
    }

    pub fn mark_manual(&mut self, field: Field) {
        if let Some((rate, offset, _)) = &mut self.auto_input {
            match field {
                Field::Rate => rate.clear(),
                Field::If => offset.clear(),
                _ => {}
            }
        }
    }

    #[cfg(test)]
    pub fn select_file(&mut self, path: &Path) {
        self.select_info(path, &RecordingInfo::read(path));
    }

    pub(crate) fn select_info(&mut self, path: &Path, info: &RecordingInfo) {
        self.detected_time = info.time;
        // A new packed recording owns its physical layout, even after a manual edit
        // or a copied run. Keep the receiver search and explicit CM selection.
        if LabSat4::packed(path) || self.format == IqFormat::Ls4Int8 {
            if !LabSat4::packed(path) {
                self.format = IqFormat::Int8;
            }
            self.manual_format = false;
            for field in [Field::Rate, Field::If] {
                self.inputs[field as usize] = TextEdit::new(self.options.value(field));
            }
            self.auto_input = Some((
                self.options.value(Field::Rate),
                self.options.value(Field::If),
                self.format,
            ));
        }
        self.apply_metadata(info.metadata);
    }

    pub(crate) fn use_preset(&mut self, mut preset: Self) {
        preset.recording = self.recording;
        preset.detected_time = self.detected_time;
        *self = preset;
    }

    pub(crate) fn recording_label(&self) -> &'static str {
        match self.recording {
            Some(Metadata::LabSat3w(_)) => "LabSat INI",
            Some(
                Metadata::InvalidPacked(_) | Metadata::Ls4(Some(Ls4Input { packed: true, .. })),
            ) => "LabSat 4 · .LS4",
            Some(Metadata::Ls4(_)) => "LabSat 4 INI",
            None => self.options.signal.title(),
        }
    }

    pub(super) fn input_error(&self) -> Option<String> {
        match self.recording {
            Some(Metadata::InvalidPacked(error)) => Some(error.into()),
            Some(Metadata::Ls4(Some(input)))
                if input.packed != (self.format == IqFormat::Ls4Int8)
                    || input.packed
                        && (self.inputs[Field::Rate as usize]
                            .text
                            .trim()
                            .parse::<u64>()
                            .ok()
                            .and_then(|ksps| ksps.checked_mul(1000))
                            != Some(input.sample_rate_hz)
                            || self.inputs[Field::If as usize]
                                .text
                                .trim()
                                .parse::<f64>()
                                .ok()
                                != Some(input.offset(self.options.signal).unwrap_or(0.0))) =>
            {
                Some(labsat::CONFLICT.into())
            }
            Some(Metadata::Ls4(Some(_))) if self.format.is_real() => {
                Some("The LabSat 4 INI specifies interleaved I/Q.".into())
            }
            Some(Metadata::Ls4(Some(_)) | Metadata::LabSat3w(_))
                if self.options.components() && !self.format.is_iq8() =>
            {
                Some("Signal conflicts with the recording INI.".into())
            }
            Some(Metadata::Ls4(Some(input))) if self.options.components() => (self.inputs
                [Field::Rate as usize]
                .text
                .trim()
                .parse::<u64>()
                .ok()
                .and_then(|k| k.checked_mul(1000))
                != Some(input.sample_rate_hz)
                || input.offset(self.options.signal).is_none_or(|v| {
                    self.inputs[Field::If as usize]
                        .text
                        .trim()
                        .parse::<f64>()
                        .ok()
                        != Some(v)
                }))
            .then(|| "Signal conflicts with the recording INI.".into()),
            Some(Metadata::LabSat3w(input)) if self.options.signal == Signal::L1c => (self.inputs
                [Field::Rate as usize]
                .text
                .trim()
                .parse::<usize>()
                .ok()
                != Some(input.rate)
                || self.inputs[Field::If as usize]
                    .text
                    .trim()
                    .parse::<f64>()
                    .ok()
                    != Some(input.offset))
            .then(|| "Signal conflicts with the recording INI.".into()),
            Some(Metadata::Ls4(Some(input))) if self.options.cnav() => {
                if !input.sample_rate_hz.is_multiple_of(1000) {
                    return Some("CNAV requires a whole number of kSps.".into());
                }
                (!self.format.is_iq8()
                    || self.inputs[Field::Rate as usize]
                        .text
                        .trim()
                        .parse::<u64>()
                        .ok()
                        != Some(input.sample_rate_hz / 1000)
                    || input.offset(self.options.signal).is_none_or(|v| {
                        self.inputs[Field::If as usize]
                            .text
                            .trim()
                            .parse::<f64>()
                            .ok()
                            != Some(v)
                    }))
                .then(|| "Signal conflicts with the recording INI.".into())
            }
            Some(Metadata::Ls4(Some(input))) => input.error().or_else(|| {
                ((input.center_hz == GPS_L2_HZ) != self.options.cm())
                    .then(|| "Signal conflicts with the recording INI.".into())
            }),
            Some(Metadata::LabSat3w(_)) if !self.options.l1ca() => {
                Some("Signal conflicts with the recording INI.".into())
            }
            Some(Metadata::Ls4(None)) => Some(
                "Unsupported LabSat 4 input layout. Expected one channel of signed Int8 I/Q."
                    .into(),
            ),
            _ => None,
        }
    }

    fn apply_metadata(&mut self, metadata: Option<Metadata>) {
        let was_auto_band = self.recording.is_some() && !self.options.l1ca();
        self.recording = metadata;
        let automatic = !self.manual_format
            && self
                .auto_input
                .as_ref()
                .is_some_and(|(rate, offset, _)| !rate.is_empty() && !offset.is_empty());
        // Switching editors also changes the format and input fields. Keep
        // explicit values available for correction when the band disagrees.
        if automatic {
            self.select_recording_band(metadata, was_auto_band);
        }
        self.options.initial_position_lla_deg_m = match metadata {
            Some(Metadata::LabSat3w(input)) => input.position,
            _ => None,
        };
        if !self.options.l1ca() && metadata.is_none() {
            return;
        }
        self.refresh_input(metadata);
    }

    fn select_recording_band(&mut self, metadata: Option<Metadata>, was_auto_band: bool) {
        if matches!(metadata, Some(Metadata::Ls4(Some(input))) if input.offset(Signal::L5).is_some())
        {
            self.select_signal(Signal::L5);
        } else if matches!(metadata, Some(Metadata::Ls4(Some(input))) if input.offset(Signal::L2c).is_some())
        {
            // The INI identifies the carrier. Only an explicit diagnostic choice
            // or a copied single-satellite record should select CM alone.
            if !self.options.cm() || !self.allows_signal(Signal::Cm) {
                self.select_signal(Signal::L2c);
            }
        } else if matches!(metadata, Some(Metadata::Ls4(Some(input))) if input.center_hz as f64 == B1I_HZ || (input.l1_offset().is_none() && input.offset(Signal::B1i).is_some()))
        {
            self.select_signal(Signal::B1i);
        } else if (metadata.is_some() || was_auto_band)
            && !(self.options.components() && self.allows_signal(self.options.signal))
        {
            self.select_signal(Signal::L1);
        }
    }

    fn refresh_input(&mut self, metadata: Option<Metadata>) {
        // A copied snapshot has explicit input settings. Only replace previously automatic values.
        let Some((rate, offset, format)) = &mut self.auto_input else {
            return;
        };
        let (new_rate, new_offset, new_format) = match metadata {
            Some(Metadata::LabSat3w(input)) => {
                (input.rate.to_string(), input.offset, IqFormat::Int8)
            }
            Some(Metadata::Ls4(Some(input))) => (
                input.rate_text(),
                input.offset(self.options.signal).unwrap_or(0.0),
                if input.packed {
                    IqFormat::Ls4Int8
                } else {
                    IqFormat::Int8
                },
            ),
            _ => {
                let defaults = Settings::default();
                (
                    defaults.value(Field::Rate),
                    defaults.intermediate_frequency_hz,
                    IqFormat::Int16,
                )
            }
        };
        for (field, previous, next) in [
            (Field::Rate, rate, new_rate),
            (Field::If, offset, new_offset.to_string()),
        ] {
            let editor = &mut self.inputs[field as usize];
            if !previous.is_empty() && editor.text == *previous {
                *editor = TextEdit::new(next.clone());
                *previous = next;
            }
        }
        if !self.manual_format && self.format == *format {
            self.format = new_format;
            *format = new_format;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{State, Status, i18n, preferences::Language};
    use rune::{Env, Runtime};
    use std::{
        io::ErrorKind,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const LS4: &str = "#LS4 config file
[config]
OP_MODE=LS4
CHN=1
QUA=8
QUAN_A=8
SFT=16
SMP=10230000
SMP_OFFSET=0
BW_DIV_A=1
[channel A]
CFA=1575420000
BUF_SIZE_A=64
[channel B]
BUF_SIZE_B=0
[channel C]
BUF_SIZE_C=0
";
    const LABSAT3W: &str =
        "#LABSAT3W\nCHN=1\nQUA=3\nSMP=10230000\nCFA=1575520000\n[PVT]\n116\n40\n95";

    fn ls4_l5() -> String {
        LS4.replace("1575420000", "1176450000")
            .replace("10230000", "30690000")
    }

    struct FixtureDir(PathBuf);

    impl FixtureDir {
        fn new() -> Self {
            static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
            let parent = std::env::temp_dir();
            let pid = std::process::id();
            loop {
                let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                let path = parent.join(format!("gnsscope-labsat-{pid}-{id}"));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!(
                        "Could not create LabSat test directory {}: {error}",
                        path.display()
                    ),
                }
            }
        }

        fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for FixtureDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_the_selected_file_supplies_automatic_time_including_after_copy_and_preset() {
        let dir = FixtureDir::new();
        let packed = dir.write("recording.LS4", [0; 128]);
        let exported = dir.write("recording.dat", [0; 128]);
        let plain = dir.write("other.iq", [0; 128]);
        let ini = dir.write(
            "recording.INI",
            format!("{LS4}[notes]\nUTC=2026-12-18T02:32:40Z\n"),
        );
        let mut draft = Draft::default();
        for path in [&packed, &exported] {
            draft.select_file(path);
            let cfg = draft.settings().unwrap();
            assert_eq!(cfg.week_mode(), WeekMode::Auto);
            assert_eq!(cfg.reference_week(), Some(2449));
            assert!(cfg.receiver().continuous_pvt.recording_time.is_some());
            assert!(matches!(cfg.recording_time, Some(RecordingTime::Utc(_))));
            Draft::validate_file(path, cfg, draft.format).unwrap();
            let saved = serde_json::to_string(&cfg).unwrap();
            let mut copy = Draft::new(serde_json::from_str(&saved).unwrap(), draft.format);
            copy.bind_recording(path);
            assert_eq!(copy.settings().unwrap(), cfg);
            copy.use_preset(Draft::new(
                Settings {
                    recording_time: None,
                    ..cfg
                },
                draft.format,
            ));
            assert_eq!(copy.settings().unwrap().reference_week(), Some(2449));
            copy.bind_recording(&plain);
            assert_eq!(copy.settings().unwrap().reference_week(), None);
            draft.select_signal(Signal::L1c);
            assert_eq!(draft.settings().unwrap().recording_time, None);
            draft.select_signal(Signal::L1);
            draft.select_file(&plain);
            assert_eq!(draft.settings().unwrap().reference_week(), None);
        }
        draft.select_file(&packed);
        let original = draft.settings().unwrap();
        fs::write(
            &ini,
            format!("{LS4}[notes]\nUTC_LOCK_TIME=2026-09-07 08:15:12"),
        )
        .unwrap();
        assert!(
            Draft::validate_file(&packed, original, draft.format)
                .unwrap_err()
                .contains("Recording time changed")
        );
        draft.select_file(&packed);
        assert_eq!(draft.settings().unwrap().reference_week(), Some(2435));
        assert_eq!(original.reference_week(), Some(2449));
        fs::write(&ini, format!("{LS4}[notes]\nDATE=19/11/2021\nTIME=17:22")).unwrap();
        draft.select_file(&packed);
        assert_eq!(draft.settings().unwrap().reference_week(), None);
    }

    #[test]
    fn same_l1_carrier_allows_two_receivers_and_b1i_uses_its_own_if() {
        let dir = FixtureDir::new();
        let mut d = Draft::default();
        for name in ["File_L1C(A).dat", "same.LS4"] {
            let path = dir.write(name, [0; 128]);
            fs::write(
                path.with_extension("ini"),
                LS4.replace("1575420000", "1575421000"),
            )
            .unwrap();
            d.select_file(&path);
            for signal in [Signal::L1, Signal::L1c, Signal::L1, Signal::L1c] {
                assert!(d.allows_signal(signal));
                d.select_signal(signal);
                let s = d.file_settings(Some(&path)).unwrap();
                assert_eq!(s.signal, signal);
                assert_eq!(
                    (s.sample_rate_hz, s.intermediate_frequency_hz),
                    (10_230_000, -1000.)
                );
                assert_eq!(
                    d.format,
                    if name.ends_with("LS4") {
                        IqFormat::Ls4Int8
                    } else {
                        IqFormat::Int8
                    }
                );
                Draft::validate_file(&path, s, d.format).unwrap();
            }
            assert!(!d.allows_signal(Signal::B1i));
            d.inputs[Field::If as usize] = TextEdit::new("1000");
            assert!(d.file_settings(Some(&path)).is_err());
        }
        let path = dir.write("b1.LS4", [0; 128]);
        dir.write("b1.ini", LS4.replace("1575420000", "1561100000"));
        d.select_file(&path);
        let s = d.file_settings(Some(&path)).unwrap();
        assert_eq!(
            (s.signal, s.intermediate_frequency_hz),
            (Signal::B1i, -2000.)
        );
        assert!(!d.allows_signal(Signal::L1c));
        assert!(Draft::validate_file(&path, s, IqFormat::Int8).is_err());
    }

    #[test]
    fn moved_recordings_block_submission_without_consuming_the_draft() {
        let dir = FixtureDir::new();
        let path = dir.0.join("original.iq");
        let moved = dir.0.join("moved.iq");
        fs::File::create(&path).unwrap().set_len(818_400).unwrap();
        for signal in [
            Signal::L1,
            Signal::L1c,
            Signal::L2c,
            Signal::Cm,
            Signal::L5,
            Signal::B1i,
        ] {
            let mut state = State {
                status: Status::Running,
                draft_path: Some(path.clone()),
                ..State::default()
            };
            state.reset_recording();
            state.draft.select_signal(signal);
            let cfg = state.draft.file_settings(Some(&path)).unwrap();
            assert_eq!(cfg.signal, signal);
            fs::rename(&path, &moved).unwrap();
            let error = state.draft.file_settings(Some(&path)).unwrap_err();
            assert!(error.contains("Change file"));
            assert!(i18n::translated(Language::Chinese, &error).contains("更换文件"));
            state.start_file();
            assert_eq!(state.draft_error.as_ref(), Some(&error));
            assert_eq!(state.draft_path.as_ref(), Some(&path));
            assert_eq!(state.draft.settings().unwrap(), cfg);
            assert!(state.queue.is_empty() && state.busy());
            assert!(state.draft.file_settings(Some(&dir.0)).is_err());
            assert!(Draft::validate_file(&dir.0, cfg, state.draft.format).is_err());
            assert_eq!(state.draft.file_settings(Some(&moved)).unwrap(), cfg);
            fs::rename(&moved, &path).unwrap();
        }
    }

    #[test]
    fn real_layout_checks_sample_boundaries_and_fixed_format_profiles() {
        let files = FixtureDir::new();
        let empty = files.write("empty.bin", []);
        let odd = files.write("odd.bin", [1, 2, 3]);
        let even = files.write("even.bin", [0; 8]);
        let mut draft = Draft::default();
        draft.set_format(IqFormat::RealInt8);
        draft.select_file(&odd);
        assert_eq!(draft.format, IqFormat::RealInt8);
        assert!(draft.file_settings(Some(&empty)).is_err());
        assert!(draft.file_settings(Some(&odd)).is_ok());
        draft.set_format(IqFormat::RealInt16);
        assert!(draft.file_settings(Some(&odd)).is_err());
        assert!(draft.file_settings(Some(&even)).is_ok());
        let raw = files.write("raw.bin", vec![0; 818_400]);
        for signal in [Signal::Cm, Signal::L2c, Signal::L5] {
            draft.select_signal(signal);
            assert_eq!(draft.format, IqFormat::Int8);
            let cfg = draft.file_settings(Some(&raw)).unwrap();
            assert_eq!(cfg.file_samples(409_200), 409_200);
            for real in [IqFormat::RealInt8, IqFormat::RealInt16] {
                assert!(Draft::validate_file(&raw, cfg, real).is_err());
                draft.set_format(real);
                assert!(draft.settings().is_err());
            }
        }
        let l1 = files.write("l1.dat", [0; 8]);
        files.write("l1.ini", LS4);
        assert!(Draft::validate_file(&l1, Settings::default(), IqFormat::RealInt8).is_err());
    }

    #[test]
    fn packed_ls4_has_an_explicit_layout_and_checks_the_sidecar_again_on_launch() {
        let files = FixtureDir::new();
        let mut draft = Draft::default();
        draft.set_format(IqFormat::RealInt16);
        draft.mark_manual(Field::Rate);
        draft.inputs[Field::Rate as usize] = TextEdit::new("");
        let l1 = files.write("first.LS4", [0; 16]);
        draft.select_file(&l1);
        assert_eq!(draft.settings().unwrap_err(), labsat::MISSING);
        files.write("first.INI", LS4.replace("1575420000", "1575520000"));
        draft.select_file(&l1);
        let cfg = draft.file_settings(Some(&l1)).unwrap();
        assert_eq!(
            (
                cfg.signal,
                cfg.sample_rate_hz,
                cfg.intermediate_frequency_hz
            ),
            (Signal::L1, 10_230_000, -100_000.)
        );
        assert_eq!(draft.format, IqFormat::Ls4Int8);
        assert!(Draft::validate_file(&l1, cfg, IqFormat::Int8).is_err());
        files.write("first.INI", LS4);
        assert!(Draft::validate_file(&l1, cfg, draft.format).is_err());
        let l2 = files.write("second.ls4", vec![0; 818_400]);
        files.write("second.ini", LS4.replace("1575420000", "1227600000"));
        draft.select_file(&l2);
        assert!(draft.file_settings(Some(&l2)).unwrap().l2c());
        draft.select_signal(Signal::Cm);
        assert!(draft.file_settings(Some(&l2)).unwrap().cm());
        assert_eq!(draft.format, IqFormat::Ls4Int8);
        let l5 = files.write("third.LS4", [0; 16]);
        files.write("third.INI", ls4_l5());
        draft.select_file(&l5);
        assert!(draft.file_settings(Some(&l5)).unwrap().l5());
        assert_eq!(draft.format, IqFormat::Ls4Int8);
        let dat = files.write("third.dat", [0; 16]);
        draft.select_file(&dat);
        assert!(draft.file_settings(Some(&dat)).unwrap().l5());
        assert_eq!(draft.format, IqFormat::Int8);
        draft.select_file(&l5);
        draft.select_file(&files.write("other.iq", [0; 8]));
        assert_eq!(draft.format, IqFormat::Int16);
        assert_eq!(draft.settings().unwrap().signal, Signal::L1);
    }

    #[test]
    fn cnav_binds_non_native_rate_signed_if_and_iq_layout_to_the_sidecar() {
        for (signal, rate, center, offset) in [
            (Signal::L2c, 8_000_000, 1_227_300_000, 300_000.),
            (Signal::L5, 32_000_000, 1_176_750_000, -300_000.),
        ] {
            for (name, format) in [
                ("band.LS4", IqFormat::Ls4Int8),
                ("band.dat", IqFormat::Int8),
            ] {
                let files = FixtureDir::new();
                let path = files.write(name, [0; 128]);
                let ini = LS4
                    .replace("1575420000", &center.to_string())
                    .replace("10230000", &rate.to_string());
                files.write("band.ini", &ini);
                let mut d = Draft::default();
                d.select_file(&path);
                let cfg = d.file_settings(Some(&path)).unwrap();
                assert_eq!(
                    (
                        cfg.signal,
                        d.format,
                        cfg.sample_rate_hz,
                        cfg.intermediate_frequency_hz
                    ),
                    (signal, format, rate, offset)
                );
                assert!(cfg.cnav_admission.is_some());
                Draft::validate_file(&path, cfg, format).unwrap();
                for bad in [IqFormat::RealInt8, IqFormat::Int16, IqFormat::RealInt16] {
                    assert!(Draft::validate_file(&path, cfg, bad).is_err());
                }
                for changed in [
                    ini.replace(&center.to_string(), &(center + 1).to_string()),
                    ini.replace(&rate.to_string(), &(rate + 1000).to_string()),
                ] {
                    files.write("band.ini", changed);
                    assert!(Draft::validate_file(&path, cfg, format).is_err());
                }
            }
        }
    }

    #[test]
    fn packed_errors_block_queue_and_reach_both_languages() {
        let files = FixtureDir::new();
        let path = files.write("sample.LS4", [0; 14]);
        for (text, error) in [
            (None, labsat::MISSING),
            (Some("#LABSAT3W"), labsat::UNSUPPORTED),
            (Some(LS4), labsat::TRUNCATED),
        ] {
            if let Some(t) = text {
                files.write("sample.ini", t);
            }
            let mut state = State {
                status: Status::Running,
                draft_path: Some(path.clone()),
                ..State::default()
            };
            state.reset_recording();
            state.start_file();
            assert!(state.queue.is_empty());
            assert_eq!(state.draft_error.as_deref(), Some(error));
            assert_ne!(i18n::translated(Language::Chinese, error), error);
        }
    }

    #[test]
    fn same_stem_sidecars_follow_file_selection() {
        let files = FixtureDir::new();
        let l1 = files.write("channel-one.DAT", [127, 128, 255, 1]);
        let legacy = files.write("legacy.ls3w", [0; 4]);
        let l5 = files.write("channel-five.dat", [0; 4]);
        let plain = files.write("unpaired.dat", [0; 4]);
        let unrelated = files.write("unrelated.iq", [0; 4]);
        files.write(
            "channel-one.INI",
            format!("\u{feff}{}", LS4.replace('\n', "\r\n")),
        );

        let mut draft = Draft::default();
        draft.select_file(&plain);
        assert_eq!(draft.settings().unwrap().sample_rate_hz, 4_000_000);
        assert_eq!(draft.format, IqFormat::Int16);

        files.write("legacy.ini", LABSAT3W);
        files.write("channel-five.ini", ls4_l5());
        files.write("unrelated.ini", LS4.replace("1575420000", "1227600000"));

        draft.select_file(&legacy);
        let settings = draft.settings().unwrap();
        assert_eq!(settings.intermediate_frequency_hz, -100_000.0);
        assert_eq!(settings.initial_position_lla_deg_m, Some([40., 116., 95.]));

        draft.select_file(&l1);
        let settings = draft.settings().unwrap();
        assert_eq!(settings.sample_rate_hz, 10_230_000);
        assert_eq!(settings.intermediate_frequency_hz, 0.0);
        assert_eq!(settings.initial_position_lla_deg_m, None);
        assert_eq!(draft.format, IqFormat::Int8);
        assert_eq!(draft.recording_label(), "LabSat 4 INI");

        draft.select_file(&l5);
        assert!(draft.settings().unwrap().l5());
        assert_eq!(draft.inputs[Field::Rate as usize].text, "30690");
        assert_eq!(draft.inputs[Field::If as usize].text, "0");
        assert_eq!(draft.format, IqFormat::Int8);
        for path in [plain, unrelated] {
            draft.select_file(&path);
            let settings = draft.settings().unwrap();
            assert_eq!(settings.sample_rate_hz, 4_000_000);
            assert_eq!(settings.intermediate_frequency_hz, 0.0);
            assert_eq!(settings.initial_position_lla_deg_m, None);
            assert_eq!(draft.format, IqFormat::Int16);
            assert_eq!(draft.recording_label(), "GPS L1 C/A");
        }
    }

    #[test]
    fn l2_sidecar_defaults_to_positioning_and_preserves_an_explicit_cm_prn() {
        let l2 = LS4.replace("1575420000", "1227600000");
        let mut draft = Draft::default();
        draft.apply_metadata(Metadata::parse(&l2, true));
        let settings = draft.settings().unwrap();
        assert!(settings.l2c() && settings.prn == 0);
        draft.apply_metadata(Metadata::parse(&l2.replace("10230000", "10230001"), true));
        assert!(
            draft
                .settings()
                .unwrap_err()
                .contains("whole number of kSps")
        );
        draft.apply_metadata(Metadata::parse(&l2, true));
        draft.select_signal(Signal::Cm);
        assert_eq!(draft.settings().unwrap().prn, 28);
        draft.inputs[Field::Prn as usize] = TextEdit::new("16");
        draft.apply_metadata(Metadata::parse(&l2, true));
        let single = draft.settings().unwrap();
        assert!(single.cm() && single.prn == 16);
        draft.select_signal(Signal::L2c);
        assert_eq!(draft.settings().unwrap(), settings);
        draft.apply_metadata(None);
        assert_eq!(draft.settings().unwrap().signal, Signal::L1);
    }

    #[test]
    fn cm_exact_sidecar_and_manual_selection_freeze_single_channel_queue() {
        let files = FixtureDir::new();
        let iq = files.write("File_L2C.dat", vec![0; 818_400]);
        let raw = files.write("manual.iq", vec![0; 818_400]);
        let l1 = files.write("File_L1C(A).dat", [0; 4]);
        files.write("File_L2C.ini", LS4.replace("1575420000", "1227600000"));
        files.write("File_L1C(A).ini", LS4);
        let mut state = State {
            status: Status::Running,
            draft_path: Some(iq.clone()),
            ..State::default()
        };
        state.reset_recording();
        assert!(state.draft.settings().unwrap().l2c());
        state.draft.select_signal(Signal::Cm);
        let settings = state.draft.settings().unwrap();
        assert_eq!((settings.signal, settings.prn), (Signal::Cm, 28));
        assert_eq!(state.draft.format, IqFormat::Int8);
        state.start_file();
        state.draft.select_file(&l1);
        assert_eq!(state.draft.settings().unwrap().signal, Signal::L1);
        assert_eq!(state.queue[0].1, settings);
        let pending = serde_json::to_string(&state.queue).unwrap();
        assert!(pending.contains("GPS-L2CM"));
        state.queue = serde_json::from_str(&pending).unwrap();
        assert_eq!(state.queue[0].1, settings);
        assert!(Draft::validate_file(&l1, settings, IqFormat::Int8).is_err());
        assert!(Draft::validate_file(&iq, Settings::default(), IqFormat::Int8).is_err());
        let mut draft = Draft::default();
        draft.select_signal(Signal::Cm);
        draft.select_file(&raw);
        assert_eq!(draft.file_settings(Some(&raw)).unwrap(), settings);
        for prn in ["0", "33"] {
            draft.inputs[Field::Prn as usize] = TextEdit::new(prn);
            assert!(draft.settings().is_err());
        }
        draft.inputs[Field::Prn as usize] = TextEdit::new("16");
        assert_eq!(draft.settings().unwrap().prn, 16);
        draft.set_format(IqFormat::Int16);
        assert!(draft.settings().is_err());
        assert!(
            Draft::validate_file(
                &raw,
                Settings {
                    intermediate_frequency_hz: 1.,
                    ..settings
                },
                IqFormat::Int8
            )
            .is_err()
        );
        assert!(
            Draft::validate_file(
                &raw,
                Settings {
                    sample_rate_hz: 4_000_000,
                    ..settings
                },
                IqFormat::Int8
            )
            .is_err()
        );
        assert!(
            Draft::validate_file(
                &files.write("odd.iq", vec![0; 818_401]),
                settings,
                IqFormat::Int8
            )
            .is_err()
        );
    }

    #[test]
    fn matching_unrecognized_ini_does_not_borrow_a_legacy_sidecar() {
        let files = FixtureDir::new();
        let path = files.write("plain.dat", [0; 4]);
        files.write("plain.ini", "[config]\nSMP=10230000");
        files.write("legacy.ini", LABSAT3W);
        let mut draft = Draft::default();
        draft.select_file(&path);
        assert_eq!(draft.settings().unwrap().sample_rate_hz, 4_000_000);
        assert_eq!(draft.format, IqFormat::Int16);
    }

    #[test]
    fn only_an_unambiguous_legacy_sidecar_can_match_by_directory() {
        let files = FixtureDir::new();
        let path = files.write("capture.dat", [0; 4]);
        files.write("notes.ini", "[config]\nSMP=8000000");
        files.write("invalid-legacy.ini", LABSAT3W.replace("CHN=1", "CHN=2"));
        files.write("legacy.ini", LABSAT3W);
        let mut draft = Draft::default();
        draft.select_file(&path);
        let settings = draft.settings().unwrap();
        assert_eq!(settings.sample_rate_hz, 10_230_000);
        assert_eq!(settings.intermediate_frequency_hz, -100_000.0);
        assert_eq!(settings.initial_position_lla_deg_m, Some([40., 116., 95.]));
        assert_eq!(draft.format, IqFormat::Int8);

        for metadata in [LS4, "#LS4 config file\n[config]\nCHN=2", LABSAT3W] {
            files.write("another.ini", metadata);
            draft.select_file(&path);
            let settings = draft.settings().unwrap();
            assert_eq!(settings.sample_rate_hz, 4_000_000);
            assert_eq!(settings.intermediate_frequency_hz, 0.0);
            assert_eq!(settings.initial_position_lla_deg_m, None);
            assert_eq!(draft.format, IqFormat::Int16);
        }
    }

    #[test]
    fn ls4_validation_reports_bands_and_sample_rates_in_both_languages() {
        for (field, value, english, chinese) in [
            (
                "1575420000",
                "1327600001",
                "Unsupported LabSat 4 band",
                "不支持此 LabSat 4 频段",
            ),
            ("1575420000", "1176450000", "L5 sample rate", "L5 采样率"),
            (
                "10230000",
                "30690000",
                "sample rate: 30690000 Hz",
                "30690000 Hz 采样率",
            ),
            (
                "10230000",
                "1022000",
                "sample rate: 1022000 Hz",
                "1022000 Hz 采样率",
            ),
            (
                "10230000",
                "10230001",
                "sample rate: 10230001 Hz",
                "10230001 Hz 采样率",
            ),
        ] {
            let mut draft = Draft::default();
            draft.apply_metadata(Metadata::parse(&LS4.replace(field, value), true));
            let error = draft.settings().unwrap_err();
            assert!(error.contains(english), "{error}");
            let translated = i18n::translated(Language::Chinese, &error);
            assert!(translated.contains(chinese), "{translated}");
        }
    }

    #[test]
    fn unsupported_ls4_follows_the_launch_control_and_cannot_be_queued() {
        let files = FixtureDir::new();
        let l2 = files.write("lower-band.dat", [0; 4]);
        files.write(
            "lower-band.ini",
            LS4.replace("1575420000", "1227600000")
                .replace("10230000", "2499000"),
        );
        let l5 = files.write("upper-band.dat", [0; 4]);
        files.write("upper-band.ini", ls4_l5().replace("30690000", "21999000"));
        for (path, rate, band_expected, rate_expected) in [
            (
                &l2,
                "2499",
                ["L2C sample rate", "L2C 采样率"],
                Some(["2500–32000", "2500–32000"]),
            ),
            (
                &l5,
                "21999",
                ["L5 sample rate", "L5 采样率"],
                Some(["22000–80000", "22000–80000"]),
            ),
        ] {
            for (index, language) in [Language::English, Language::Chinese]
                .into_iter()
                .enumerate()
            {
                let mut state = State {
                    status: Status::Running,
                    draft_path: Some(path.clone()),
                    ..State::default()
                };
                state.ui.language = language;
                state.reset_recording();
                assert_eq!(state.draft.inputs[Field::Rate as usize].text, rate);
                assert_eq!(state.draft.inputs[Field::If as usize].text, "0");
                assert_eq!(state.draft.format, IqFormat::Int8);
                state.start_file();
                assert!(state.queue.is_empty());
                assert!(state.draft_error.is_some());

                let mut rt =
                    Runtime::new(state, crate::workbench::view, (1568., 900.), Env::default());
                rt.frame(0.2);
                for (visible, key, hidden) in [
                    (true, "draft-error", "recording-check-error"),
                    (false, "recording-check-error", "draft-error"),
                ] {
                    rt.update(move |s, _| s.configuration_open = visible);
                    rt.frame(0.3);
                    rt.settle_all();
                    rt.frame(0.3);
                    let elements = rt.elements();
                    assert!(
                        !elements
                            .iter()
                            .any(|e| !e.exiting && !e.inert && e.key.as_deref() == Some(hidden))
                    );
                    assert!(
                        elements.iter().any(|element| {
                            !element.exiting
                                && !element.inert
                                && element.key.as_deref() == Some(key)
                                && element.text.as_ref().is_some_and(|text| {
                                    text.contains(band_expected[index])
                                        && rate_expected
                                            .is_none_or(|expected| text.contains(expected[index]))
                                })
                        }),
                        "{key}: {}",
                        band_expected[index]
                    );
                }
            }
        }
    }

    #[test]
    fn ls4_validates_channel_layout() {
        for (field, invalid) in [
            ("OP_MODE=LS4", "OP_MODE=OTHER"),
            ("CHN=1", "CHN=2"),
            ("QUA=8", "QUA=3"),
            ("QUAN_A=8", "QUAN_A=16"),
            ("SFT=16", "SFT=8"),
            ("SMP_OFFSET=0", "SMP_OFFSET=1000"),
            ("BW_DIV_A=1", "BW_DIV_A=2"),
            ("BUF_SIZE_A=64", "BUF_SIZE_A=0"),
            ("BUF_SIZE_B=0", "BUF_SIZE_B=64"),
            ("BUF_SIZE_C=0", "BUF_SIZE_C=64"),
            ("[channel A]", "[channel B]"),
        ] {
            let mut draft = Draft::default();
            draft.apply_metadata(Metadata::parse(&LS4.replace(field, invalid), true));
            assert!(
                draft.settings().unwrap_err().contains("input layout"),
                "{invalid}"
            );
        }
    }

    #[test]
    fn changing_a_file_rechecks_manual_input_and_never_queues_a_conflicting_preset() {
        let dir = FixtureDir::new();
        let l1 = dir.write("first.dat", [0; 32]);
        dir.write(
            "first.ini",
            format!("{LS4}[notes]\nUTC=2026-12-18T02:32:40Z\n"),
        );
        let l2 = dir.write("second.dat", [0; 32]);
        dir.write("second.ini", LS4.replace("1575420000", "1227600000"));
        let mut s = State {
            status: Status::Running,
            ..State::default()
        };
        s.draft.select_file(&l1);
        assert!(s.draft.detected_time.is_some());
        s.draft.mark_manual(Field::Rate);
        s.draft.inputs[Field::Rate as usize] = TextEdit::new("8000");
        let settings = s.draft.settings().unwrap();
        let error = s.draft.file_settings(Some(&l1)).unwrap_err();
        assert!(
            error.contains("INI")
                && i18n::translated(Language::Chinese, &error).contains("重置参数")
        );
        assert_eq!(
            Draft::validate_file(&l1, settings, s.draft.format).unwrap_err(),
            error
        );
        s.draft.select_file(&l2);
        assert!(s.draft.detected_time.is_none());
        assert_eq!(s.draft.inputs[Field::Rate as usize].text, "8000");
        assert!(s.draft.file_settings(Some(&l2)).is_err());
        s.draft_path = Some(l2.clone());
        s.reset_recording();
        assert!(s.draft.file_settings(Some(&l2)).unwrap().l2c());
        s.draft.use_preset(Draft::new(settings, IqFormat::Int8));
        assert!(s.draft.detected_time.is_none());
        s.start_file();
        assert_eq!(s.draft_path, Some(l2));
        assert!(s.draft_error.is_some() && s.queue.is_empty());
        assert!(s.busy());
    }

    #[test]
    fn signal_choices_stay_on_one_line_at_fractional_scale() {
        let dir = FixtureDir::new();
        let l1 = dir.write("l1.dat", [0; 128]);
        dir.write("l1.ini", LS4);
        let plain = dir.write("unrestricted.iq", [0; 128]);
        let mut rt = Runtime::new(
            State::default(),
            crate::workbench::view,
            (1080., 700.),
            Env::new(true, 1.5),
        );
        rt.frame(0.2);
        for (path, last) in [(plain, "signal-b1i"), (l1, "signal-l1c")] {
            rt.drop_files(vec![path], Some((500., 300.)));
            rt.frame(0.2);
            let [left, _, width, _] = rt.presented("signal-selector").unwrap().0;
            let [x, y, w, _] = rt.presented("signal-l1ca").unwrap().0;
            let [end_x, end_y, end_w, _] = rt.presented(last).unwrap().0;
            assert!((end_y - y).abs() < 1. && end_x >= x + w, "{last}");
            assert!((0.0..=3.0).contains(&(left + width - end_x - end_w)));
        }
    }

    #[test]
    fn paired_drop_presents_one_read_only_band_or_an_actionable_layout_error() {
        let dir = FixtureDir::new();
        let mut rt = Runtime::new(
            State::default(),
            crate::workbench::view,
            (1568., 900.),
            Env::default(),
        );
        rt.frame(0.2);
        for (filename, ini, expected) in [
            (
                "two.dat",
                LS4.replace("1575420000", "1227600000"),
                Some(Signal::L2c),
            ),
            ("five.dat", ls4_l5(), Some(Signal::L5)),
            (
                "one.LS4",
                LS4.replace("1575420000", "1561098000"),
                Some(Signal::B1i),
            ),
            ("broken.dat", LS4.replace("CHN=1", "CHN=2"), None),
        ] {
            let path = dir.write(filename, [0; 128]);
            let sidecar = path.with_extension("ini");
            fs::write(&sidecar, ini).unwrap();
            rt.drop_files(vec![sidecar, path.clone()], Some((500., 300.)));
            rt.frame(0.2);
            assert_eq!(rt.state.draft_path.as_ref(), Some(&path));
            assert!(rt.state.notice.is_none());
            let nodes = rt.elements();
            let element = |key: &str| nodes.iter().find(|e| e.key.as_deref() == Some(key));
            assert!(element("signal-selector").is_none());
            assert!(
                element("open-iq").unwrap().focusable && element("clear-draft").unwrap().focusable
            );
            assert_eq!(
                element("start-analysis").unwrap().focusable,
                expected.is_some()
            );
            if let Some(signal) = expected {
                assert_eq!(rt.state.draft.options.signal, signal);
                let line = element("signal-readout").unwrap();
                assert!(!line.focusable && line.help.as_ref().unwrap().contains("INI"));
                assert!(
                    nodes.iter().any(|e| e.path.starts_with(&line.path)
                        && e.text.as_deref() == Some(signal.title()))
                );
                assert_eq!(element("l2c-mode").is_some(), signal == Signal::L2c);
                assert_eq!(element("l5-policy").is_some(), signal == Signal::L5);
            } else {
                assert!(!element("signal-unavailable").unwrap().focusable);
                assert!(
                    element("draft-error").is_some() && element("recording-check-error").is_none()
                );
            }
        }
    }

    #[test]
    fn manual_settings_and_presets_take_precedence_over_metadata_defaults() {
        let mut draft = Draft::default();
        draft.mark_manual(Field::Rate);
        draft.mark_manual(Field::If);
        draft.inputs[Field::If as usize] = TextEdit::new("125000");
        draft.set_format(IqFormat::Int16);
        draft.apply_metadata(Metadata::parse(LS4, true));
        let settings = draft.settings().unwrap();
        assert_eq!(settings.sample_rate_hz, 4_000_000);
        assert_eq!(settings.intermediate_frequency_hz, 125_000.0);
        assert_eq!(draft.format, IqFormat::Int16);
        let l5 = ls4_l5();
        draft.apply_metadata(Metadata::parse(&l5, true));
        assert_eq!(draft.inputs[Field::Rate as usize].text, "4000");
        assert_eq!(draft.inputs[Field::If as usize].text, "125000");
        assert_eq!(draft.format, IqFormat::Int16);
        assert!(draft.settings().unwrap_err().contains("30690000 Hz"));

        let preset = Settings {
            sample_rate_hz: 8_000_000,
            intermediate_frequency_hz: -250_000.0,
            ..Settings::default()
        };
        draft.apply_metadata(Metadata::parse(LS4, true));
        draft.use_preset(Draft::new(preset, IqFormat::Int16));
        assert_eq!(draft.settings().unwrap(), preset);
        let l2 = LS4.replace("1575420000", "1227600000");
        draft.apply_metadata(Metadata::parse(&l2, true));
        draft.use_preset(Draft::new(preset, IqFormat::Int16));
        assert_eq!(draft.inputs[Field::Rate as usize].text, "8000");
        assert_eq!(draft.inputs[Field::If as usize].text, "-250000");
        assert_eq!(draft.format, IqFormat::Int16);
        assert!(draft.settings().unwrap_err().contains("conflicts"));
        draft.apply_metadata(None);
        assert_eq!(draft.settings().unwrap(), preset);
        assert_eq!(draft.format, IqFormat::Int16);
    }

    #[test]
    fn metadata_respects_manual_rate_and_clears_stale_position() {
        let mut draft = Draft::default();
        draft.inputs[Field::Rate as usize] = TextEdit::new("8000");
        draft.apply_metadata(Metadata::parse(LABSAT3W, false));
        let s = draft.settings().unwrap();
        assert_eq!(s.sample_rate_hz, 8000000);
        assert_eq!(s.intermediate_frequency_hz, -100000.0);
        assert_eq!(s.initial_position_lla_deg_m, Some([40., 116., 95.]));
        assert!(draft.format == IqFormat::Int8);
        draft.apply_metadata(None);
        assert!(
            draft
                .settings()
                .unwrap()
                .initial_position_lla_deg_m
                .is_none()
        );
        assert_eq!(draft.settings().unwrap().sample_rate_hz, 8000000);
    }
}
