//! IS-GPS-800 §6.2. Each sparse row lists the zero-based symbol positions
//! of a parity check, including both the information and parity symbols.
include!("checks.inl");

pub(super) fn decode(input: &[f32; 1748]) -> Option<([u8; 600], [u8; 274], [u16; 2])> {
    let (eph, a) = block(&input[..1200], &SF2)?;
    let (page, b) = block(&input[1200..], &SF3)?;
    Some((eph, page, [a, b]))
}

/// Layered normalized min-sum. Positive log likelihood favours bit zero.
/// Use the old check-to-variable message exactly once when visiting an edge.
fn block<const M: usize>(input: &[f32], rows: &[&[u16]; M]) -> Option<([u8; M], u16)> {
    if input.len() != M * 2
        || input.iter().any(|v| !v.is_finite())
        || input.iter().filter(|&&v| v != 0.).count() < M
    {
        return None;
    }
    let mut posterior = input.to_vec();
    let mut previous = vec![[0f32; 9]; M];
    for iteration in 0..=24 {
        if rows.iter().all(|row| {
            !row.iter()
                .fold(false, |v, &j| v ^ (posterior[j as usize] < 0.))
        }) {
            let bits = std::array::from_fn(|i| u8::from(posterior[i] < 0.));
            // An empty block can satisfy both a linear code and its CRC.
            if bits.iter().all(|&b| b == 0) {
                return None;
            }
            let changed = input
                .iter()
                .zip(&posterior)
                .filter(|(a, b)| (**a < 0.) != (**b < 0.))
                .count();
            return super::super::crc24q_valid(&bits).then_some((bits, changed as u16));
        }
        if iteration == 24 {
            break;
        }
        for (&row, messages) in rows.iter().zip(&mut previous) {
            let mut minimum = f32::INFINITY;
            let mut second = minimum;
            let mut negative = false;
            for (&j, &old) in row.iter().zip(messages.iter()) {
                let v = &mut posterior[j as usize];
                *v -= old;
                negative ^= *v < 0.;
                let magnitude = v.abs();
                second = second.min(magnitude.max(minimum));
                minimum = minimum.min(magnitude);
            }
            for (&j, message) in row.iter().zip(messages) {
                let v = &mut posterior[j as usize];
                let magnitude = if v.abs() == minimum { second } else { minimum };
                *message = magnitude.min(100.) * if negative ^ (*v < 0.) { -0.8 } else { 0.8 };
                *v += *message;
            }
        }
    }
    None
}

#[cfg(test)]
pub(super) fn encode<const M: usize>(bits: &[u8; M]) -> Vec<u8> {
    let rows: &[&[u16]] = match M {
        600 => &SF2,
        274 => &SF3,
        _ => unreachable!(),
    };
    for pivot in [0, 1] {
        let mut word = bits.to_vec();
        word.push(pivot);
        for row in &rows[..M - 1] {
            let (last, cols) = row.split_last().unwrap();
            assert_eq!(*last as usize, word.len());
            word.push(cols.iter().fold(0, |q, &j| q ^ word[j as usize]));
        }
        if rows[M - 1].iter().fold(0, |q, &j| q ^ word[j as usize]) == 0 {
            return word;
        }
    }
    unreachable!()
}
