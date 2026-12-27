//! Stream GPS L1C IQ to three CSV files with per-component tracking and one
//! ranging decision per satellite. The receiver has no external aiding.
#[path = "common/iq.rs"]
mod iq;
use gnss_core::{
    receiver::l1c::{self, RangeStatus},
    signal::{SignalId, SignalKey},
};
use iq::{field, Run};
use std::{io::Write, sync::atomic::AtomicBool};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Run {
        cfg,
        file,
        prns,
        parallel,
        mut epochs,
        mut obs,
        mut nav,
    } = iq::parse(|p| SignalKey::new(SignalId::GpsL1Cd, p))?;
    writeln!(epochs,"sample,elapsed_s,receiver_week,receiver_sow,gps_week,gps_sow,available,used,x_m,y_m,z_m,clock_s,gdop,rms_m,ve_mps,vn_mps,vu_mps")?;
    writeln!(obs,"sample,satellite,data_segment,data_state,data_origin,data_cn0,data_hz,pilot_segment,pilot_state,pilot_origin,pilot_cn0,pilot_hz,overlay,unhealthy,status,used,component,pseudorange_m,tx_week,tx_sow,x_m,y_m,z_m,clock_s,doppler_hz")?;
    writeln!(nav,"decision_sample_exclusive,satellite,segment,start_sample,inverted,sf1_errors,sf2_errors,sf3_errors,toi,itow,week,start_sow,page,toe_s,top_s,wn_op,unhealthy,ura_ed,ura_ned0,integrity,tgd_s,isc_l1cd_s,isc_l1cp_s,continuous_time")?;
    let summaries = l1c::process(
        file,
        cfg,
        &prns,
        parallel,
        &AtomicBool::new(false),
        |m, decision| {
            let b = &m.broadcast;
            let [h, a, p] = m.corrected;
            writeln!(nav,"{decision},G{:02},{},{},{},{h},{a},{p},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            b.key.prn(),m.segment,m.sample,m.inverted,b.toi,b.itow,b.start.week,b.start.sow,b.page,b.toe_s(),b.top_s,b.wn_op,
            b.unhealthy,b.ura_ed,b.ura_ned0,b.integrity,field(b.tgd_s),field(b.isc_l1cd_s),field(b.isc_l1cp_s),m.continuous_time)
        },
        |e| {
            write!(
                epochs,
                "{},{},{},{},{},{},{},{}",
                e.sample,
                e.sample as f64 / f64::from(cfg.sample_rate_hz),
                field(e.receiver_time.map(|t| t.week)),
                field(e.receiver_time.map(|t| t.sow)),
                field(e.system_time.map(|t| t.week)),
                field(e.system_time.map(|t| t.sow)),
                e.observations.iter().filter(|r| r.range.is_some()).count(),
                e.observations.iter().filter(|r| r.used).count()
            )?;
            if let Some(p) = e.position {
                let [x, y, z] = p.ecef;
                write!(
                    epochs,
                    ",{x},{y},{z},{},{},{}",
                    p.clock_bias_s, p.gdop, p.residual_rms_m
                )?;
            } else {
                write!(epochs, ",,,,,,")?;
            }
            if let Some(v) = e.velocity {
                let [x, y, z] = v.enu_velocity_mps;
                writeln!(epochs, ",{x},{y},{z}")?;
            } else {
                writeln!(epochs, ",,,")?;
            }
            for r in e.observations {
                write!(obs, "{},G{:02}", e.sample, r.data.key.prn())?;
                for v in [r.data, r.pilot] {
                    write!(
                        obs,
                        ",{},{:?},{},{},{}",
                        v.segment,
                        v.state,
                        field(v.origin),
                        field(v.cn0_db_hz),
                        field(v.doppler_hz)
                    )?;
                }
                let status = match r.status {
                    RangeStatus::Rejected(g) => format!("{g:?}"),
                    v => format!("{v:?}"),
                };
                write!(
                    obs,
                    ",{},{},{status},{}",
                    field(r.pilot.overlay),
                    field(r.unhealthy),
                    r.used
                )?;
                if let Some(v) = r.range {
                    let [x, y, z] = v.satellite.ecef;
                    writeln!(
                        obs,
                        ",{},{},{},{},{x},{y},{z},{},{}",
                        v.key.signal().as_str(),
                        v.pseudorange_m,
                        v.transmit.week,
                        v.transmit.sow,
                        v.satellite.clock_correction_s,
                        v.doppler_hz
                    )?;
                } else {
                    writeln!(obs, ",,,,,,,,,")?;
                }
            }
            Ok(())
        },
    )?;
    for mut writer in [epochs, obs, nav] {
        writer.flush()?;
    }
    for (prn, pair) in prns.iter().zip(summaries.as_chunks::<2>().0) {
        eprintln!("G{prn:02} L1CD {:?} L1CP {:?}", pair[0], pair[1]);
    }
    Ok(())
}
