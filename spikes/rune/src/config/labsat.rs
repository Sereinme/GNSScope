use super::{Draft, Field, IqFormat, TextEdit};
use std::{fs, path::Path};

struct Metadata {
    rate: usize,
    offset: f64,
    position: Option<[f64; 3]>,
}

impl Metadata {
    fn parse(text: &str) -> Option<Self> {
        if !text
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with("#LABSAT")
        {
            return None;
        }
        let value = |key: &str| {
            text.lines().find_map(|line| {
                let (name, value) = line.split_once('=')?;
                name.trim()
                    .eq_ignore_ascii_case(key)
                    .then_some(value.trim())
            })
        };
        if value("CHN")? != "1" || value("QUA")? != "3" {
            return None;
        }
        let hz = value("SMP")?.parse::<f64>().ok()?;
        let offset = 1_575_420_000.0 - value("CFA")?.parse::<f64>().ok()?;
        if !(1_023_000.0..=24_000_000.0).contains(&hz)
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
        Some(Self {
            rate: hz as usize / 1000,
            offset,
            position,
        })
    }

    fn adjacent(path: &Path) -> Option<Self> {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut fallback = None;
        let mut ambiguous = false;
        for entry in fs::read_dir(dir).ok()?.flatten() {
            let ini = entry.path();
            if !ini
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ini"))
                || !entry
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() <= 1048576)
            {
                continue;
            }
            let Some(metadata) = fs::read_to_string(&ini).ok().and_then(|s| Self::parse(&s)) else {
                continue;
            };
            if ini
                .file_stem()
                .zip(path.file_stem())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
            {
                return Some(metadata);
            }
            ambiguous |= fallback.replace(metadata).is_some();
        }
        if ambiguous { None } else { fallback }
    }
}

impl Draft {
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

    pub fn select_file(&mut self, path: &std::path::Path) {
        self.apply_metadata(Metadata::adjacent(path));
    }

    fn apply_metadata(&mut self, metadata: Option<Metadata>) {
        self.options.initial_position_lla_deg_m = metadata.as_ref().and_then(|m| m.position);
        self.labsat = metadata.is_some();
        // A copied snapshot has explicit input settings. Only replace previously automatic values.
        let Some((rate, offset, format)) = &mut self.auto_input else {
            return;
        };
        let (new_rate, new_offset, new_format) = metadata
            .map_or((4000, 0.0, IqFormat::Int16), |m| {
                (m.rate, m.offset, IqFormat::Int8)
            });
        for (field, previous, next) in [
            (Field::Rate, rate, new_rate.to_string()),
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
    #[test]
    fn metadata_respects_manual_rate_and_clears_stale_position() {
        let mut draft = Draft::default();
        draft.inputs[Field::Rate as usize] = TextEdit::new("8000");
        draft.apply_metadata(Metadata::parse(
            "#LABSAT3W\nCHN=1\nQUA=3\nSMP=10230000\nCFA=1575520000\n[PVT]\n116\n40\n95",
        ));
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
