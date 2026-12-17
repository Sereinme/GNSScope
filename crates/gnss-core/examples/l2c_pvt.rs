//! Run `l2c_pvt INPUT.dat [observations.csv] > epochs.csv`.
use gnss_core::l2c;
use std::{
    env,
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
    sync::atomic::AtomicBool,
};

fn cell<T: ToString>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_default()
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let input = args.next().expect("expected input IQ path");
    let mut obs = args
        .next()
        .map(File::create_new)
        .transpose()?
        .map(BufWriter::new);
    let mut out = BufWriter::new(io::stdout().lock());
    writeln!(out,"sample,processed_samples,status,cm,cl,frames,eph,measurements,rx_week,rx_sow,gps_week,gps_sow,x_m,y_m,z_m,lat_deg,lon_deg,height_m,clock_bias_s,n,prns,rms_m,gdop,pdop,hdop,vdop,vx_mps,vy_mps,vz_mps,clock_drift_sps")?;
    if let Some(w) = &mut obs {
        writeln!(w,"sample,prn,symbol_sample,segment,cm,cl,cl_phase,cn0_dbhz,doppler_hz,ratio,soft,frames,type,frame_start,next_tow_s,week,toe_s,code_week,code_sow,tx_sow,pseudorange_m,used,residual_m,az_rad,el_rad,iono_m,tropo_m,sigma_m,residual_mps,jitter_cm_chips")?;
    }
    let cancel = AtomicBool::new(false);
    let mut result = Ok(());
    let run = l2c::process(Path::new(&input), &cancel, |e| {
        result = write_epoch(&mut out, obs.as_mut(), &e);
        if result.is_err() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    });
    result?;
    run?;
    if let Some(w) = &mut obs {
        w.flush()?;
    }
    out.flush()
}

fn write_epoch(
    out: &mut impl Write,
    obs: Option<&mut impl Write>,
    e: &l2c::Epoch,
) -> io::Result<()> {
    let rows = &e.channels;
    let p = e.solution.as_ref();
    let v = e.velocity.as_ref();
    let mut fields = vec![
        e.sample.to_string(),
        e.processed_samples.to_string(),
        e.status.to_owned(),
        rows.iter().filter(|s| s.locked).count().to_string(),
        rows.iter().filter(|s| s.cl_locked).count().to_string(),
        rows.iter().map(|s| s.frames).sum::<u64>().to_string(),
        rows.iter().filter(|s| s.ephemeris).count().to_string(),
        rows.iter()
            .filter(|s| s.measurement.is_some())
            .count()
            .to_string(),
    ];
    for t in [e.receiver_time, e.gps_time] {
        fields.extend([cell(t.map(|t| t.week)), cell(t.map(|t| t.sow))]);
    }
    for i in 0..3 {
        fields.push(cell(p.map(|p| p.ecef[i])));
    }
    fields.extend([
        cell(p.map(|p| p.lla[0].to_degrees())),
        cell(p.map(|p| p.lla[1].to_degrees())),
        cell(p.map(|p| p.lla[2])),
        cell(p.map(|p| p.clock_bias_s)),
        cell(p.map(|p| p.n_sats)),
        cell(p.map(|p| {
            p.used_prns
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        })),
        cell(p.map(|p| p.residual_rms_m)),
        cell(p.map(|p| p.gdop)),
        cell(p.map(|p| p.pdop)),
        cell(p.map(|p| p.hdop)),
        cell(p.map(|p| p.vdop)),
    ]);
    for i in 0..3 {
        fields.push(cell(v.map(|v| v.ecef_velocity_mps[i])));
    }
    fields.push(cell(v.map(|v| v.clock_drift_sps)));
    writeln!(out, "{}", fields.join(","))?;
    if let Some(w) = obs {
        for r in rows {
            let d = p.and_then(|p| p.satellite_diagnostics.iter().find(|d| d.prn == r.prn));
            let rate = v.and_then(|v| {
                v.used_prns
                    .iter()
                    .position(|&prn| prn == r.prn)
                    .map(|i| v.residuals_mps[i])
            });
            let fields = [
                e.sample.to_string(),
                r.prn.to_string(),
                r.sample.to_string(),
                r.segment.to_string(),
                r.locked.to_string(),
                r.cl_locked.to_string(),
                cell(r.cl_phase),
                r.cn0_dbhz.to_string(),
                r.doppler_hz.to_string(),
                r.ratio.to_string(),
                r.soft.to_string(),
                r.frames.to_string(),
                cell(r.message_type),
                cell(r.frame_start_sample),
                cell(r.next_tow_s),
                cell(r.week),
                cell(r.toe_s),
                cell(r.transmit_time.map(|t| t.week)),
                cell(r.transmit_time.map(|t| t.sow)),
                cell(r.measurement.map(|m| m.transmit_time_sow)),
                cell(r.measurement.map(|m| m.pseudorange_m)),
                d.is_some().to_string(),
                cell(d.map(|d| d.residual_m)),
                cell(d.map(|d| d.azimuth_rad)),
                cell(d.map(|d| d.elevation_rad)),
                cell(d.map(|d| d.iono_delay_m)),
                cell(d.map(|d| d.tropo_delay_m)),
                cell(d.map(|d| d.pseudorange_sigma_m)),
                cell(rate),
                cell(r.measurement.map(|m| m.tracking_jitter_chips)),
            ];
            writeln!(w, "{}", fields.join(","))?;
        }
    }
    Ok(())
}
