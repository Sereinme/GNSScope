//! BDS-SIS-ICD-B1I and IS-GPS-800 spreading sequences. Logical zero maps to +1.
use super::{SignalId, SignalKey};
use std::sync::OnceLock;

// Phase selections C01–C63. Stage one is the most significant bit.
const B1I_PHASE: [u16; 63] = [
    0x500, 0x480, 0x440, 0x420, 0x408, 0x404, 0x402, 0x401, 0x210, 0x180, 0x140, 0x120, 0x108,
    0x104, 0x102, 0x101, 0x0c0, 0x0a0, 0x088, 0x084, 0x082, 0x081, 0x060, 0x048, 0x044, 0x042,
    0x041, 0x028, 0x024, 0x022, 0x021, 0x00c, 0x00a, 0x009, 0x006, 0x005, 0x003, 0x610, 0x580,
    0x520, 0x508, 0x502, 0x501, 0x4c0, 0x484, 0x460, 0x448, 0x442, 0x441, 0x424, 0x40c, 0x406,
    0x405, 0x310, 0x250, 0x214, 0x1c0, 0x184, 0x160, 0x148, 0x142, 0x141, 0x124,
];

// (Weil index, one-based insertion point), G01–G32.
#[rustfmt::skip]
const DATA: [(usize, usize); 32] = [
    (5097, 181), (5110, 359), (5079, 72), (4403, 1110), (4121, 1480), (5043, 5034),
    (5042, 4622), (5104, 1), (4940, 4547), (5035, 826), (4372, 6284), (5064, 4195),
    (5084, 368), (5048, 1), (4950, 4796), (5019, 523), (5076, 151), (3736, 713),
    (4993, 9850), (5060, 5734), (5061, 34), (5096, 6142), (4983, 190), (4783, 644),
    (4991, 467), (4815, 5384), (4443, 801), (4769, 594), (4879, 4450), (4894, 9437),
    (4985, 4307), (5056, 5906),
];
#[rustfmt::skip]
const PILOT: [(usize, usize); 32] = [
    (5111, 412), (5109, 161), (5108, 1), (5106, 303), (5103, 207), (5101, 4971),
    (5100, 4496), (5098, 5), (5095, 4557), (5094, 485), (5093, 253), (5091, 4676),
    (5090, 1), (5081, 66), (5080, 4485), (5069, 282), (5068, 193), (5054, 5211),
    (5044, 729), (5027, 4848), (5026, 982), (5014, 5955), (5004, 9805), (4980, 670),
    (4915, 464), (4909, 29), (4893, 429), (4885, 394), (4832, 616), (4824, 9457),
    (4591, 4429), (3706, 4771),
];

// L1CO S1 polynomial and initial state. G01–G32 use S1 alone.
#[rustfmt::skip]
const OVERLAY: [(u16, u16); 32] = [
    (0o5111, 0o3266), (0o5421, 0o2040), (0o5501, 0o1527), (0o5403, 0o3307),
    (0o6417, 0o3756), (0o6141, 0o3026), (0o6351, 0o0562), (0o6501, 0o0420),
    (0o6205, 0o3415), (0o6235, 0o0337), (0o7751, 0o0265), (0o6623, 0o1230),
    (0o6733, 0o2204), (0o7627, 0o1440), (0o5667, 0o2412), (0o5051, 0o3516),
    (0o7665, 0o2761), (0o6325, 0o3750), (0o4365, 0o2701), (0o4745, 0o1206),
    (0o7633, 0o1544), (0o6747, 0o1774), (0o4475, 0o0546), (0o4225, 0o2213),
    (0o7063, 0o3707), (0o4423, 0o2051), (0o6651, 0o3650), (0o4161, 0o1777),
    (0o7237, 0o3203), (0o4473, 0o1762), (0o5477, 0o2100), (0o6163, 0o0571),
];

fn b1i(mask: u16) -> Vec<i8> {
    let (mut g1, mut g2) = (0x2aau16, 0x2aau16);
    let shift = |r: u16, taps: u16| (r >> 1) | (((r & taps).count_ones() as u16 & 1) << 10);
    (0..2046)
        .map(|_| {
            let bit = (g1 ^ (g2 & mask).count_ones() as u16) & 1;
            g1 = shift(g1, 0b10000011111);
            g2 = shift(g2, 0b11111001101);
            1 - 2 * bit as i8
        })
        .collect()
}

fn l1c((w, insertion): (usize, usize)) -> Vec<i8> {
    const N: usize = 10_223;
    const LEGENDRE: [i8; N] = {
        let mut l = [1; N];
        let mut i = 1;
        while i <= N / 2 {
            l[(i * i) % N] = -1;
            i += 1;
        }
        l
    };
    let mut primary = Vec::with_capacity(N + 7);
    for i in 0..N {
        if i + 1 == insertion {
            primary.extend([1, -1, -1, 1, -1, 1, 1]);
        }
        primary.push(LEGENDRE[i] * LEGENDRE[(i + w) % N]);
    }
    primary
}

pub(super) fn overlay(index: usize) -> &'static [i8] {
    static CODES: [OnceLock<[i8; 1800]>; 32] = [const { OnceLock::new() }; 32];
    CODES[index].get_or_init(|| {
        let (poly, mut reg) = OVERLAY[index];
        std::array::from_fn(|_| {
            let chip = 1 - 2 * ((reg >> 10) & 1) as i8;
            let feedback = (reg & (poly >> 1)).count_ones() as u16 & 1;
            reg = ((reg << 1) & 0x7ff) | feedback;
            chip
        })
    })
}

/// One primary period before applying navigation symbols or secondary code.
/// Samples are at the exact subcarrier half-cycle rate, in transmission order.
#[derive(Clone, Debug)]
pub struct Replica {
    pub primary: Vec<i8>,
    pub waveform: Vec<i8>,
}

impl Replica {
    /// Generate a B1I, L1CD or L1CP replica. Existing receivers own their codes.
    pub fn new(key: SignalKey) -> Option<Self> {
        let index = usize::from(key.prn() - 1);
        let primary = match key.signal() {
            SignalId::BdsB1ID1 | SignalId::BdsB1ID2 => b1i(B1I_PHASE[index]),
            SignalId::GpsL1Cd => l1c(DATA[index]),
            SignalId::GpsL1Cp => l1c(PILOT[index]),
            _ => return None,
        };
        let waveform = match key.signal() {
            SignalId::GpsL1Cd => primary.iter().flat_map(|&c| [c, -c]).collect(),
            SignalId::GpsL1Cp => primary
                .iter()
                .enumerate()
                .flat_map(|(i, &c)| {
                    let half = if matches!(i % 33, 0 | 4 | 6 | 29) {
                        1
                    } else {
                        6
                    };
                    (0..12).map(move |j| if j / half % 2 == 0 { c } else { -c })
                })
                .collect(),
            _ => primary.clone(),
        };
        Some(Self { primary, waveform })
    }
}
