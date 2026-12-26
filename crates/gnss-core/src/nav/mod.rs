pub mod b1i;
pub mod cnav;
pub mod cnav2;
pub mod decoder;
pub mod ephemeris;
pub mod source;

/// MSB first, including the transmitted CRC. CNAV and both CNAV-2 blocks
/// share the CRC-24Q polynomial and a zero initial state.
fn crc24q_valid(bits: &[u8]) -> bool {
    let mut crc = 0u32;
    for &bit in bits {
        crc = (crc << 1) | u32::from(bit);
        if crc & (1 << 24) != 0 {
            crc ^= 0x1864cfb;
        }
    }
    crc == 0
}

pub use decoder::NavDecoder;
pub use ephemeris::{
    ephemeris_catalog_from_map, ephemeris_map_from_catalog_at_time, parse_iono,
    parse_rinex_ephemeris_catalog, parse_rinex_ionosphere_params, select_ephemeris,
    select_ephemeris_from_candidates, Ephemeris, EphemerisCatalog, EphemerisCollector,
    EphemerisMap, EphemerisSelectionConfig, IonoParams,
};
pub use source::{
    is_compressed_rinex_nav_path, load_optional_rinex_ephemeris_catalog, load_optional_rinex_iono,
    load_optional_rinex_nav_capabilities, read_optional_rinex_nav_text, RinexEphemerisFallback,
    RinexIonoFallback, RinexNavCandidate, RinexNavCapabilities, RinexNavConfig, RinexNavSourceKind,
    DEFAULT_RINEX_NAV_ENV,
};
