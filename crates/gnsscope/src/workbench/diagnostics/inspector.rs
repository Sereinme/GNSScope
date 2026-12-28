//! Read-only snapshot context and the inspector's per-run view state.
use super::{acquisition, chart, data::Metric};
use crate::State;
use crate::receiver::{Epoch, Run};
use crate::workbench::locked;

#[derive(Default)]
pub(in crate::workbench) struct Inspector {
    pub configuration: bool,
    pub(super) pinned: Option<Context>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::workbench) struct Context {
    pub index: usize,
    pub prn: Option<u8>,
}

impl Inspector {
    pub fn pinned(&self) -> bool {
        self.pinned.is_some()
    }

    pub fn context(&self, state: &State) -> Context {
        self.pinned.unwrap_or(Context {
            index: state.cursor(),
            prn: state.focus_prn,
        })
    }

    pub fn toggle_pin(state: &mut State) {
        let context = Context {
            index: state.cursor(),
            prn: state.focus_prn,
        };
        let has_epoch = state
            .display_run()
            .is_some_and(|run| run.epochs.get(context.index).is_some());
        let inspector = &mut state.diagnostics.inspector;
        inspector.pinned = if inspector.pinned.is_none() && has_epoch {
            Some(context)
        } else {
            None
        };
    }
}

#[derive(Clone, Copy)]
pub(in crate::workbench) struct TrackingValue {
    pub key: &'static str,
    pub name: &'static str,
    pub value: Option<f32>,
    pub prior: Option<(f32, usize)>,
    pub unit: &'static str,
    pub decimals: usize,
}

fn measurements(epoch: &Epoch, prn: u8) -> [Option<f32>; 4] {
    let Some(sat) = locked::satellites(&epoch.telemetry.satellites).find(|sat| sat.prn == prn)
    else {
        return [None; 4];
    };
    let track = epoch.telemetry.tracks.iter().find(|track| track.prn == prn);
    Metric::ALL.map(|metric| metric.value(sat, track))
}

pub(in crate::workbench) fn tracking(
    state: &State,
    run: &Run,
    context: Context,
    prn: u8,
) -> [TrackingValue; 4] {
    let mut current = run
        .epochs
        .get(context.index)
        .map_or([None; 4], |epoch| measurements(epoch, prn));
    // A weak reading belongs only to this cursor. The separate last-valid
    // rows below still search confirmed snapshots exclusively.
    if let Some(value) = locked::weak_cn0_at(&run.epochs, context.index, prn) {
        current[Metric::Cn0 as usize] = Some(value as f32);
    }
    let l = state.ui.language;
    let mut values = std::array::from_fn(|i| {
        let metric = Metric::ALL[i];
        let (key, name, unit) = match metric {
            Metric::Cn0 => ("cn0", "C/N₀", "dB-Hz"),
            Metric::Doppler => ("doppler", l.choose("Doppler", "多普勒"), "Hz"),
            Metric::Lock => ("pll", l.choose("PLL lock", "PLL 锁定度"), ""),
            Metric::DllError => ("dll", l.choose("DLL error", "DLL 误差"), "chip"),
        };
        TrackingValue {
            key,
            name,
            value: current[i],
            prior: None,
            unit,
            decimals: match metric {
                // Match the single-satellite tracking readouts, including prior samples.
                Metric::Cn0 => 1,
                Metric::Lock => 3,
                _ => metric.decimals(),
            },
        }
    });
    if values.iter().any(|v| v.value.is_none()) {
        let settings = state.shown_settings();
        let at = run.epoch_ms(context.index, settings);
        for (index, epoch) in run.epochs[..context.index.min(run.epochs.len())]
            .iter()
            .enumerate()
            .rev()
        {
            let earlier = measurements(epoch, prn);
            for (value, sample) in values.iter_mut().zip(earlier) {
                if value.value.is_none()
                    && value.prior.is_none()
                    && let Some(sample) = sample
                {
                    value.prior = Some((sample, at.saturating_sub(run.epoch_ms(index, settings))));
                }
            }
            if values
                .iter()
                .all(|v| v.value.is_some() || v.prior.is_some())
            {
                break;
            }
        }
    }
    values
}

pub(in crate::workbench) struct Readout {
    pub name: String,
    pub value: String,
    pub prn: Option<u8>,
}

impl From<(String, String)> for Readout {
    fn from((name, value): (String, String)) -> Self {
        Self {
            name,
            value,
            prn: None,
        }
    }
}

pub(in crate::workbench) fn acquisition_rows(state: &State) -> Vec<Readout> {
    acquisition::inspector_rows(state)
}

pub(in crate::workbench) fn chart_rows(state: &State) -> Vec<(String, String)> {
    chart::inspector_rows(state)
}
