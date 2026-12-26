//! Stream B1I IQ to epoch and per-satellite CSV diagnostics.
use gnss_core::{
    receiver::{b1i, component::Config},
    signal::SignalKey,
};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::PathBuf,
    sync::atomic::AtomicBool,
};

fn field<T: ToString>(v: Option<T>) -> String {
    v.map(|n| n.to_string()).unwrap_or_default()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = std::env::args_os().skip(1).collect();
    let usage="expected IQ_PATH OUT_DIR FS_HZ IF_HZ PRNS_CSV [serial|parallel [CHUNK_SAMPLES [DOPPLER_MAX_HZ]]]";
    if !(5..=8).contains(&a.len()) {
        return Err(usage.into());
    }
    let arg = |i: usize| a[i].to_str().ok_or(usage);
    let prns = arg(4)?
        .split(',')
        .map(str::parse::<u8>)
        .collect::<Result<Vec<_>, _>>()?;
    let mut cfg = Config::new(SignalKey::b1i(prns[0]).ok_or(usage)?, arg(2)?.parse()?);
    cfg.if_hz = arg(3)?.parse()?;
    let parallel = match a.get(5).map(|v| v.to_str()) {
        None | Some(Some("parallel")) => true,
        Some(Some("serial")) => false,
        _ => return Err(usage.into()),
    };
    if a.len() > 6 {
        cfg.chunk_samples = arg(6)?.parse()?;
    }
    if a.len() > 7 {
        cfg.doppler_max_hz = arg(7)?.parse()?;
    }
    cfg.validate()?;
    let file = File::open(&a[0])?;
    let out = PathBuf::from(&a[1]);
    fs::create_dir(&out)?;
    let writer =
        |name: &str| -> io::Result<_> { Ok(BufWriter::new(File::create_new(out.join(name))?)) };
    let mut epochs = writer("epochs.csv")?;
    let mut obs = writer("observations.csv")?;
    let mut nav = writer("frames.csv")?;
    writeln!(epochs,"sample,elapsed_s,receiver_week,receiver_sow,bdt_week,bdt_sow,available,used,x_m,y_m,z_m,latitude_deg,longitude_deg,height_m,clock_s,gdop,rms_m,ve_mps,vn_mps,vu_mps")?;
    writeln!(obs,"sample,satellite,component,segment,state,origin,cn0_db_hz,doppler_hz,orbit,sat_h1,ura_index,status,used,pseudorange_m,tx_week,tx_sow,x_m,y_m,z_m,clock_s")?;
    writeln!(nav,"decision_sample_exclusive,satellite,segment,start_sample,id,page,bdt_start_ms,corrected,inverted,orbit,bdt_week,toe_s,tgd1_s,tgd2_s,sent_sow,sat_h1,ura_index,aodc,aode,x_m,y_m,z_m,clock_s")?;
    let summary = b1i::process(
        file,
        cfg,
        &prns,
        parallel,
        &AtomicBool::new(false),
        |m, decision| {
            let f = &m.frame;
            write!(
                nav,
                "{decision},C{:02},{},{},{},{},{},{},{}",
                f.key().prn(),
                m.segment,
                m.sample,
                f.id(),
                field(f.page()),
                f.start_ms(),
                f.corrected,
                m.inverted
            )?;
            if let Some(b) = &m.broadcast {
                let [t1, t2] = b.group_delays_s();
                write!(
                    nav,
                    ",{:?},{},{},{t1},{t2},{},{},{},{},{}",
                    b.orbit(),
                    b.sent().week,
                    b.reference().sow,
                    b.sent().sow,
                    b.sat_h1(),
                    b.ura_index(),
                    b.aodc(),
                    b.aode()
                )?;
                if let Some(sat) = b.position(b.sent()) {
                    let [x, y, z] = sat.ecef;
                    writeln!(nav, ",{x},{y},{z},{}", sat.clock_correction_s)?;
                } else {
                    writeln!(nav, ",,,,")?;
                }
            } else {
                writeln!(nav, ",,,,,,,,,,,,,,")?;
            }
            Ok(())
        },
        |e| {
            let t = e.receiver_time;
            write!(
                epochs,
                "{},{},{},{},{},{},{},{}",
                e.sample,
                e.sample as f64 / cfg.sample_rate_hz as f64,
                field(t.map(|v| v.week)),
                field(t.map(|v| v.sow)),
                field(e.system_time.map(|v| v.week)),
                field(e.system_time.map(|v| v.sow)),
                e.observations.iter().filter(|r| r.range.is_some()).count(),
                e.observations.iter().filter(|r| r.used).count()
            )?;
            if let Some(p) = e.position {
                let [x, y, z] = p.ecef;
                write!(
                    epochs,
                    ",{x},{y},{z},{},{},{},{},{},{}",
                    p.lla[0].to_degrees(),
                    p.lla[1].to_degrees(),
                    p.lla[2],
                    p.clock_bias_s,
                    p.gdop,
                    p.residual_rms_m
                )?;
            } else {
                write!(epochs, ",,,,,,,,,")?;
            }
            if let Some(v) = e.velocity {
                let [x, y, z] = v.enu_velocity_mps;
                writeln!(epochs, ",{x},{y},{z}")?;
            } else {
                writeln!(epochs, ",,,")?;
            }
            for r in e.observations {
                write!(
                    obs,
                    "{},C{:02},{},{},{:?},{},{},{},{},{},{},{:?},{}",
                    e.sample,
                    r.key.prn(),
                    r.key.signal().as_str(),
                    r.segment,
                    r.state,
                    field(r.sample),
                    field(r.cn0_db_hz),
                    field(r.doppler_hz),
                    field(r.orbit.map(|v| format!("{v:?}"))),
                    field(r.sat_h1),
                    field(r.ura_index),
                    r.status,
                    r.used
                )?;
                if let Some(r) = r.range {
                    let [x, y, z] = r.satellite.ecef;
                    writeln!(
                        obs,
                        ",{},{},{},{x},{y},{z},{}",
                        r.pseudorange_m,
                        r.transmit.week,
                        r.transmit.sow,
                        r.satellite.clock_correction_s
                    )?;
                } else {
                    writeln!(obs, ",,,,,,,")?;
                }
            }
            Ok(())
        },
    )?;
    for mut file in [epochs, obs, nav] {
        file.flush()?;
    }
    for (p, s) in prns.iter().zip(summary) {
        eprintln!("C{p:02} {s:?}");
    }
    Ok(())
}
