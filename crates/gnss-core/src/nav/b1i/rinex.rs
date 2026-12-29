//! BeiDou D1/D2 navigation records (RINEX 3.05, table A14).
use super::{Bdt, Orbit};
use crate::{
    nav::{
        ephemeris::{rinex_records, RinexRecord},
        read_optional_rinex_nav_text, Ephemeris, RinexNavCandidate, RinexNavConfig,
    },
    pvt::{satpos::b1i_position, SatPos},
    signal::{Constellation, SignalId, SignalKey},
};
use std::{collections::BTreeMap, path::Path};

/// RINEX supplies accuracy in metres and may omit the transmission time.
/// Keep these records separate from decoded frames and GPS-only callers.
#[derive(Debug, Clone)]
pub struct RinexEphemeris {
    key: SignalKey,
    orbit: Orbit,
    reference: Bdt,
    clock_reference: Bdt,
    sent: Option<Bdt>,
    accuracy_m: f64,
    tgd2: f64,
    elements: Ephemeris,
}

pub type RinexCatalog = BTreeMap<SignalKey, Vec<RinexEphemeris>>;

#[derive(Debug, Clone)]
pub struct RinexFallback {
    pub catalog: RinexCatalog,
    pub candidate: RinexNavCandidate,
}

/// Return the first configured source with B1I records. A GPS-only file
/// earlier in the search order must not hide a subsequent BeiDou file.
pub fn load_optional_rinex_catalog(
    iq_path: &Path,
    config: &RinexNavConfig,
) -> Option<RinexFallback> {
    config
        .candidates_for_iq_path(iq_path)
        .into_iter()
        .find_map(|candidate| {
            let contents = read_optional_rinex_nav_text(&candidate.path)?;
            let catalog = parse_rinex_catalog(&contents);
            (!catalog.is_empty()).then_some(RinexFallback { catalog, candidate })
        })
}

/// Read Cxx records, preserving their order and unhealthy sets for diagnostics.
pub fn parse_rinex_catalog(contents: &str) -> RinexCatalog {
    let mut catalog = RinexCatalog::new();
    for record in rinex_records(contents, Constellation::BeiDou) {
        if let Some(eph) = RinexEphemeris::parse(record) {
            catalog.entry(eph.key).or_default().push(eph);
        }
    }
    catalog
}

/// Choose the nearest healthy orbit, breaking ties by clock age. A message
/// known to have been sent after the requested epoch is not yet available.
pub fn select_rinex_ephemeris(
    catalog: &RinexCatalog,
    key: SignalKey,
    t: Bdt,
) -> Option<&RinexEphemeris> {
    catalog
        .get(&key)?
        .iter()
        .filter(|e| e.key == key && e.usable_at(t) && e.sent.is_none_or(|s| t.difference(s) >= 0.0))
        .min_by(|a, b| {
            let age = |r| t.difference(r).abs();
            age(a.reference)
                .total_cmp(&age(b.reference))
                .then_with(|| age(a.clock_reference).total_cmp(&age(b.clock_reference)))
        })
}

impl RinexEphemeris {
    fn parse(record: RinexRecord<'_>) -> Option<Self> {
        let mut e = record.elements()?;
        let key = SignalKey::b1i(e.prn)?;
        let orbit = Orbit::from_b1i(key.signal() == SignalId::BdsB1ID2, e.sqrt_a)?;
        let reference = Bdt {
            week: e.week_number,
            sow: e.toe,
        };
        let clock_reference = Bdt {
            week: record.clock_week(),
            sow: e.toc,
        };
        let accuracy_m = record.field(6, 1)?;
        e.iodc = record.integer(7, 2)?;
        if e.week_number_conflict
            || e.sv_health > 1
            || e.iode > 31
            || e.iodc > 31
            || e.eccentricity >= 0.1
            || !(0.0..=8192.0).contains(&accuracy_m)
            || clock_reference.difference(reference).abs() > 7200.0
        {
            return None;
        }

        // Transmission time is relative to the reported Toe week, even
        // when it is negative or just above 604800 at a week boundary.
        let tx = record.field(7, 1)?;
        let sent = if tx == 0.999999999999e9 {
            None
        } else {
            let offset = tx - reference.sow;
            if offset.abs() > 7200.0 {
                return None;
            }
            Some(reference.offset(offset)?)
        };
        Some(Self {
            key,
            orbit,
            reference,
            clock_reference,
            sent,
            accuracy_m,
            tgd2: record.field(6, 4)?,
            elements: e,
        })
    }

    pub fn key(&self) -> SignalKey {
        self.key
    }
    pub fn orbit(&self) -> Orbit {
        self.orbit
    }
    pub fn reference(&self) -> Bdt {
        self.reference
    }
    pub fn clock_reference(&self) -> Bdt {
        self.clock_reference
    }
    pub fn sent(&self) -> Option<Bdt> {
        self.sent
    }
    pub fn accuracy_m(&self) -> f64 {
        self.accuracy_m
    }
    pub fn sat_h1(&self) -> bool {
        self.elements.sv_health != 0
    }
    pub fn aode(&self) -> u8 {
        self.elements.iode
    }
    pub fn aodc(&self) -> u8 {
        self.elements.iodc as u8
    }
    pub fn group_delays_s(&self) -> [f64; 2] {
        [self.elements.tgd, self.tgd2]
    }

    fn usable_at(&self, t: Bdt) -> bool {
        !self.sat_h1()
            && self.accuracy_m > 0.0
            && self.accuracy_m < 8192.0
            && t.valid()
            && t.difference(self.reference).abs() <= 7200.0
            && t.difference(self.clock_reference).abs() <= 7200.0
    }

    /// ECEF metres and B1I clock seconds including relativity and -TGD1.
    pub fn position(&self, t: Bdt) -> Option<SatPos> {
        if !self.usable_at(t) {
            return None;
        }
        let p = b1i_position(&self.elements, t.sow, self.orbit == Orbit::Geo);
        (p.clock_correction_s.is_finite() && p.ecef.iter().all(|x| x.is_finite())).then_some(p)
    }
}
