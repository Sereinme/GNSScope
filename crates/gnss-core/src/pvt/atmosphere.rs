//! Atmospheric delay models: Klobuchar ionosphere and Saastamoinen troposphere.
//!
//! Both return delay in meters. Ported from RTKLIB `ionmodel` / `tropmodel`.

use crate::nav::ephemeris::IonoParams;

const C_LIGHT: f64 = 299_792_458.0;

/// BDS-SIS-ICD-B1I 3.0 §5.2.4.7. Geographic pierce point on a 375 km
/// shell, BDT seconds and a cosine with a bounded period.
pub(crate) fn b1i_iono(iono: &IonoParams, lat: f64, lon: f64, az: f64, el: f64, bdt: f64) -> f64 {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let z = 6378. / (6378. + 375.) * el.cos();
    let psi = FRAC_PI_2 - el - z.asin();
    let phi = (lat.sin() * psi.cos() + lat.cos() * psi.sin() * az.cos())
        .clamp(-1., 1.)
        .asin();
    let lambda = lon + (psi.sin() * az.sin() / phi.cos()).clamp(-1., 1.).asin();
    let t = (bdt + lambda * 43200. / PI).rem_euclid(86400.) - 50400.;
    let x = phi.abs() / PI;
    let polynomial = |[a, b, c, d]: [f64; 4]| a + x * (b + x * (c + x * d));
    let period = polynomial(iono.beta).clamp(72000., 172800.);
    let day = if t.abs() < period / 4. {
        polynomial(iono.alpha).max(0.) * (TAU * t / period).cos()
    } else {
        0.
    };
    C_LIGHT * (5e-9 + day) / (1. - z * z).sqrt()
}

/// Klobuchar ionospheric delay [m]. Standard 8-parameter α/β model.
///
/// Inputs:
/// - `iono`: broadcast α/β coefficients
/// - `lat`, `lon`: receiver geodetic latitude/longitude [rad]
/// - `az`, `el`: satellite azimuth/elevation [rad]
/// - `gpst`: GPS seconds of week [s]
pub fn klobuchar_iono(iono: &IonoParams, lat: f64, lon: f64, az: f64, el: f64, gpst: f64) -> f64 {
    klobuchar(
        iono,
        lat,
        lon,
        az / std::f64::consts::PI,
        el,
        gpst,
        std::f64::consts::FRAC_PI_2,
    )
}

/// §20.3.3.5.2.5 uses radians for the trigonometric functions of azimuth.
pub(crate) fn l2c_iono(iono: &IonoParams, lat: f64, lon: f64, az: f64, el: f64, gpst: f64) -> f64 {
    l1c_iono(iono, lat, lon, az, el, gpst) * (77.0_f64 / 60.0).powi(2)
}

pub(crate) fn l1c_iono(iono: &IonoParams, lat: f64, lon: f64, az: f64, el: f64, gpst: f64) -> f64 {
    klobuchar(iono, lat, lon, az, el, gpst, 1.57)
}

fn klobuchar(iono: &IonoParams, lat: f64, lon: f64, a: f64, el: f64, gpst: f64, limit: f64) -> f64 {
    // Semi-circle convention (per IS-GPS-200)
    let phii = lat / std::f64::consts::PI; // user lat [sc]
    let lambdai = lon / std::f64::consts::PI; // user lon [sc]
    let e = el / std::f64::consts::PI; // elevation [sc]

    // Earth-centred angle [sc]
    let psi = 0.0137 / (e + 0.11) - 0.022;

    // Sub-ionospheric latitude [sc], clamp ±0.416
    let phiu = phii + psi * a.cos();
    let phiu = phiu.clamp(-0.416, 0.416);

    // Sub-ionospheric longitude [sc]
    let lambdau = lambdai + psi * a.sin() / (phiu * std::f64::consts::PI).cos();

    // Geomagnetic latitude [sc]
    let phim = phiu + 0.064 * ((lambdau - 1.617) * std::f64::consts::PI).cos();

    // Local time [s]
    let mut t = 43_200.0 * lambdau + gpst;
    while t < 0.0 {
        t += 86_400.0;
    }
    while t >= 86_400.0 {
        t -= 86_400.0;
    }

    // Slant factor
    let f = 1.0 + 16.0 * (0.53 - e).powi(3);

    // Amplitude [s]
    let mut amp =
        iono.alpha[0] + phim * (iono.alpha[1] + phim * (iono.alpha[2] + phim * iono.alpha[3]));
    if amp < 0.0 {
        amp = 0.0;
    }

    // Period [s]
    let mut per =
        iono.beta[0] + phim * (iono.beta[1] + phim * (iono.beta[2] + phim * iono.beta[3]));
    if per < 72_000.0 {
        per = 72_000.0;
    }

    // Phase [radians]
    let x = 2.0 * std::f64::consts::PI * (t - 50_400.0) / per;

    // Delay [s]: half-cosine if |x| < π/2, else constant 5 ns term
    let t_iono = if x.abs() < limit {
        f * (5e-9 + amp * (1.0 + x * x * (-0.5 + x * x / 24.0)))
    } else {
        f * 5e-9
    };

    t_iono * C_LIGHT
}

/// Saastamoinen tropospheric delay [m]. Standard atmosphere (P, T, RH hardcoded
/// per CONTEXT.md; GUI-configurable later).
///
/// `lat`, `h`: receiver geodetic latitude [rad], height above ellipsoid [m].
/// `el`: satellite elevation [rad].
pub fn saastamoinen_trop(lat: f64, h: f64, el: f64) -> f64 {
    // Standard meteorological parameters at sea level
    let p0 = 1013.25; // sea-level pressure [hPa]
    let t0 = 293.15; // sea-level temperature [K] (~20°C)
    let rh = 0.5; // relative humidity

    let hgt = h; // height above ellipsoid [m]
    let _ = lat;

    // Pressure/temperature at receiver height (simple lapse). Clamp the
    // pressure factor to avoid NaN when the WLS iterate is far from the
    // surface (e.g. Earth-center init → altitude can be negative or huge).
    let lapse_factor = (1.0 - 2.2557e-5 * hgt).max(0.01);
    let pres = p0 * lapse_factor.powf(5.2568);
    let temp = (t0 - 6.5e-3 * hgt).max(220.0); // clamp temperature to >= -53°C
    let e0 = rh * 6.108 * ((17.15 * temp - 4684.0) / (temp - 38.45)).exp();

    // Zenith wet delay
    let zwd = 0.002_277 * (1255.0 / temp + 0.05) * e0;
    // Zenith hydrostatic delay
    let zhd = 0.002_277 * pres;

    // Mapping function (simple 1/sin(el))
    let sin_el = el.sin();
    if sin_el < 0.1 {
        return (zhd + zwd) * 10.0;
    } // cap at low elevation
    (zhd + zwd) / sin_el
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b1i_uses_absolute_geographic_latitude_and_bdt_local_time() {
        let iono = IonoParams {
            valid: true,
            alpha: [1e-8, 4e-8, 0., 0.],
            beta: [0.; 4],
        };
        for lat in [-0.25, 0.25] {
            let delay = |t| {
                b1i_iono(
                    &iono,
                    lat * std::f64::consts::PI,
                    std::f64::consts::FRAC_PI_2,
                    0.,
                    std::f64::consts::FRAC_PI_2,
                    t,
                )
            };
            assert!((delay(28800.) - C_LIGHT * 25e-9).abs() < 1e-10);
            assert!((delay(86400.) - C_LIGHT * 5e-9).abs() < 1e-10);
        }
    }

    #[test]
    fn test_klobuchar_typical_range() {
        let iono = IonoParams {
            alpha: [1.0e-8, 1.0e-9, -5.0e-9, 1.0e-10],
            beta: [1.0e5, 1.0e5, -1.0e5, 1.0e5],
            valid: true,
        };
        // Mid-latitude, moderate elevation, midday
        let lat = 41.0_f64.to_radians();
        let lon = 2.0_f64.to_radians();
        let az = 45.0_f64.to_radians();
        let el = 45.0_f64.to_radians();
        let gpst = 43_200.0; // noon
        let delay = klobuchar_iono(&iono, lat, lon, az, el, gpst);
        // Typical Klobuchar delay: 1–20 m at zenith, scaled by slant factor.
        assert!(delay > 0.0 && delay < 100.0, "delay = {}", delay);
    }

    #[test]
    fn test_saastamoinen_zenith() {
        let lat = 41.0_f64.to_radians();
        let h = 50.0;
        let el = std::f64::consts::FRAC_PI_2; // zenith
        let delay = saastamoinen_trop(lat, h, el);
        // Zenith tropo delay ~2.3–2.5 m at sea level.
        assert!(delay > 2.0 && delay < 3.0, "delay = {}", delay);
    }
}
