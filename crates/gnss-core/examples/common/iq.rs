use gnss_core::{receiver::component::Config, signal::SignalKey};
use std::{
    fs::{self, File},
    io::{self, BufWriter},
    path::PathBuf,
};

pub fn field<T: ToString>(v: Option<T>) -> String {
    v.map(|n| n.to_string()).unwrap_or_default()
}

pub struct Run {
    pub cfg: Config,
    pub prns: Vec<u8>,
    pub parallel: bool,
    pub file: File,
    pub epochs: BufWriter<File>,
    pub obs: BufWriter<File>,
    pub nav: BufWriter<File>,
}

pub fn parse(key: impl Fn(u8) -> Option<SignalKey>) -> Result<Run, Box<dyn std::error::Error>> {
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
    let mut cfg = Config::new(key(prns[0]).ok_or(usage)?, arg(2)?.parse()?);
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
    Ok(Run {
        cfg,
        prns,
        parallel,
        file,
        epochs: writer("epochs.csv")?,
        obs: writer("observations.csv")?,
        nav: writer("frames.csv")?,
    })
}
