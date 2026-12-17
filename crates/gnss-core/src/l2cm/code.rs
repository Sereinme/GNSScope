//! IS-GPS-200N Table 3-IIa, PRNs 1–32. The low bit leaves the register first.
const INITIAL: [u32; 32] = [
    0o742417664,
    0o756014035,
    0o002747144,
    0o066265724,
    0o601403471,
    0o703232733,
    0o124510070,
    0o617316361,
    0o047541621,
    0o733031046,
    0o713512145,
    0o024437606,
    0o021264003,
    0o230655351,
    0o001314400,
    0o222021506,
    0o540264026,
    0o205521705,
    0o064022144,
    0o120161274,
    0o044023533,
    0o724744327,
    0o045743577,
    0o741201660,
    0o700274134,
    0o010247261,
    0o713433445,
    0o737324162,
    0o311627434,
    0o710452007,
    0o722462133,
    0o050172213,
];

/// One period at the native sample rate. Gate off the interleaved CL slots.
pub(super) fn replica(prn: u8, length: usize, samples_per_chip: usize) -> Option<Vec<i8>> {
    let mut register = *INITIAL.get(usize::from(prn.checked_sub(1)?))?;
    let mut samples = vec![0; length * samples_per_chip];
    for chip in samples.chunks_exact_mut(samples_per_chip) {
        let bit = register & 1;
        chip[..samples_per_chip / 2].fill(if bit == 0 { 1 } else { -1 });
        register = (register >> 1) ^ (bit * 0o445112474);
    }
    Some(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    // FNV-1a over the 10230 unpacked bits of PocketSDR gen_code_L2CM()[::2],
    // commit 696404b6712cb8e7e9bb85b6b14e089bbc90e88e. No runtime reference needed.
    #[test]
    fn complete_periods_and_slot_order() {
        let expected = [
            0xf60a50483973cd60,
            0xfd4175a5528a0356,
            0xbfb451f1708a2b1c,
            0xa821c334acedc90e,
            0x93197d5d5abce118,
            0xa1a2a7179a7ccdd6,
            0x2a1e879ab63de2e4,
            0x334cb6880f1e2842,
            0xb9de2d6797279cc2,
            0xd35d5aa358753a54,
            0x7955735a201673fc,
            0x4c5b286495841f7c,
            0x64b1c2a813e32754,
            0xa021f1c7d0dfa9a2,
            0x57ee78eda6ded9b0,
            0xf91bf73c7a3f6b58,
            0x9b2335529d772068,
            0x891cd49282be7244,
            0x56ffe72c07360c8c,
            0x20f563275aa8cbb0,
            0x0709caef16934a0c,
            0xcf7509a7e20575a8,
            0x451210480eda36e0,
            0xbfda026c62dec824,
            0x600d1707deabb948,
            0x8b5e2e705c3c760a,
            0xa46a4782c3cd7ca4,
            0x7b8f2e49d68e2a1a,
            0x2ad7f9524ac87a5c,
            0x190bec71f8dff0b8,
            0xfbe13d09019a67a2,
            0xbcb616fc72a2e960,
        ];
        for (i, hash) in expected.into_iter().enumerate() {
            let code = replica(i as u8 + 1, 10230, 20).unwrap();
            let mut actual = 0xcbf29ce484222325_u64;
            for chip in code.as_chunks::<20>().0 {
                assert!(chip[0].abs() == 1 && chip[..10] == [chip[0]; 10]);
                assert_eq!(chip[10..], [0; 10]);
                actual = (actual ^ u64::from(chip[0] < 0)).wrapping_mul(0x100000001b3);
            }
            assert_eq!(actual, hash, "G{:02}", i + 1);
        }
        assert!(replica(0, 10230, 20).is_none());
        assert!(replica(33, 10230, 20).is_none());
    }
}
