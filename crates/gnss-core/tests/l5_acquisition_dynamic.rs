//! Replay one publication from the independent moving transmitter.
use gnss_core::l5::FS;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};

#[test]
#[ignore = "set L5_DYNAMIC_IQ to the unchanged l5_navigation dynamic File_L5.dat"]
fn multi_source_sidelobe_after_cancellation() {
    use gnss_core::l5::{process, Event};
    use std::sync::atomic::AtomicBool;
    // One publication suffices. A different pilot from the one cancelled
    // contributes a coherent cross-code peak, even on the raw NH check.
    let mut file = File::open(std::env::var_os("L5_DYNAMIC_IQ").unwrap()).unwrap();
    file.seek(SeekFrom::Start(25 * FS * 2)).unwrap();
    let mut locks = vec![];
    let n = process(file.take(2 * FS / 5), &AtomicBool::new(false), |e| {
        for event in e.events {
            if let Event::Lock { prn, .. } = event {
                locks.push(prn);
            }
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(n, FS / 5);
    assert_eq!(locks, [1, 2, 3, 4, 5, 6]);
}
