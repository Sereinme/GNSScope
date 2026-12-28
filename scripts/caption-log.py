"""In-memory event trace in a single-use CI checkout. No new message handler in shipped binaries."""
import hashlib
import os
from pathlib import Path


def instrument(text):
    assert hashlib.sha256(text.encode()).hexdigest() == '1bb3ca2d0079e843538de3d745eb85626fde9063b83a2c93c6abd61fa11a0718'
    source = '    let state: &State = &state;\n    if !framed(hwnd) {'
    assert text.count(source) == 1
    return text.replace(source, '''    let state: &State = &state;
    std::thread_local! {
        static LOG363: std::cell::RefCell<Vec<(usize, u32, usize, isize, bool)>> = std::cell::RefCell::new(Vec::with_capacity(128));
    }
    if message == 0x8363 && wparam == 363 {
        let log = LOG363.with(|events| events.borrow().iter().copied()
            .filter(|entry| entry.0 == hwnd as usize)
            .map(|(_, msg, wp, lp, pressed)| format!("[{msg},{wp},{lp},{pressed}]\\n"))
            .collect::<String>());
        return isize::from(std::fs::write("messages.jsonl", log).is_ok());
    }
    if matches!(message, WM_GETICON | WM_SIZE | WM_NCLBUTTONDOWN | WM_NCLBUTTONUP | WM_LBUTTONUP | WM_CANCELMODE | WM_CAPTURECHANGED | WM_MOUSEMOVE | WM_SYSCOMMAND) {
        let pressed = matches!(state.caption.get(), CaptionState::Pressed { .. });
        LOG363.with(|events| events.borrow_mut().push((hwnd as usize, message, wparam, lparam, pressed)));
    }
    if !framed(hwnd) {''')


if __name__ == '__main__':
    assert os.environ.get('GITHUB_REF') == 'refs/heads/qa/089-win32-capture' and os.environ.get('GITHUB_ACTIONS') == 'true'
    home = Path(os.environ.get('CARGO_HOME', Path.home()/'.cargo'))
    frame, = (home/'git/checkouts').glob('rune-*/17fec8d*/crates/rune/src/platform/win32/frame.rs')
    frame.write_text(instrument(frame.read_text(encoding='utf-8')), encoding='utf-8')
    print('Recording only caption lifecycles in the disposable Windows job')
