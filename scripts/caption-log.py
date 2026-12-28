"""In-memory event trace in a single-use CI checkout. No new message handler in shipped binaries."""
import hashlib
import os
from pathlib import Path


def instrument(text):
    assert hashlib.sha256(text.encode()).hexdigest() == '1bb3ca2d0079e843538de3d745eb85626fde9063b83a2c93c6abd61fa11a0718'
    source = '    let state: &State = &state;\n    if !framed(hwnd) {'
    assert text.count(source) == 1
    post = '            PostMessageW(hwnd, WM_SYSCOMMAND, command as WPARAM, 0);'
    release = '            ReleaseCapture();\n            if !over { return; }'
    assert text.count(post)==text.count(release)==1
    text = text.replace(release, '''            winit::LOG363.with(|events| events.borrow_mut().push((hwnd as usize, 0x10001, InSendMessageEx(std::ptr::null_mut()) as usize, 0, over)));
''' + release)
    text = text.replace(post, '''            let accepted = PostMessageW(hwnd, WM_SYSCOMMAND, command as WPARAM, 0);
            let error = if accepted == 0 { windows_sys::Win32::Foundation::GetLastError() } else { 0 };
            winit::LOG363.with(|events| events.borrow_mut().push((hwnd as usize, 0x10002, command as usize, error as isize, accepted != 0)));''')
    return text.replace(source, '''    let state: &State = &state;
    if message == 0x8363 && wparam == 363 {
        let log = winit::LOG363.with(|events| events.borrow().iter().copied()
            .filter(|entry| entry.0 == hwnd as usize)
            .map(|(_, msg, wp, lp, pressed)| format!("[{msg},{wp},{lp},{pressed}]\\n"))
            .collect::<String>());
        return isize::from(std::fs::write("messages.jsonl", log).is_ok());
    }
    if matches!(message, WM_GETICON | WM_SIZE | WM_NCLBUTTONDOWN | WM_NCLBUTTONUP | WM_LBUTTONUP | WM_CANCELMODE | WM_CAPTURECHANGED | WM_MOUSEMOVE | WM_SYSCOMMAND) {
        let pressed = matches!(state.caption.get(), CaptionState::Pressed { .. });
        winit::LOG363.with(|events| events.borrow_mut().push((hwnd as usize, message, wparam, lparam, pressed)));
    }
    if !framed(hwnd) {''')


def instrument_winit(text):
    assert hashlib.sha256(text.encode()).hexdigest() == 'b0bb4fdddef889f295f91271e8cc42d833a147a20b868db76b89478ce97c3e42'
    source = '                if !handled {\n                    TranslateMessage(&msg);'
    assert text.count(source)==1
    return text.replace(source, '''                if msg.message == WM_SYSCOMMAND {
                    crate::LOG363.with(|events| events.borrow_mut().push((msg.hwnd as usize, 0x10003, msg.wParam, msg.lParam, handled)));
                }
''' + source)


store = '''
#[cfg(target_os = "windows")]
std::thread_local! {
    #[doc(hidden)]
    pub static LOG363: std::cell::RefCell<Vec<(usize, u32, usize, isize, bool)>> = std::cell::RefCell::new(Vec::with_capacity(128));
}
'''


if __name__ == '__main__':
    assert os.environ.get('GITHUB_REF') == 'refs/heads/qa/089-win32-capture' and os.environ.get('GITHUB_ACTIONS') == 'true'
    home = Path(os.environ.get('CARGO_HOME', Path.home()/'.cargo'))
    frame, = (home/'git/checkouts').glob('rune-*/17fec8d*/crates/rune/src/platform/win32/frame.rs')
    winit=frame.parents[5]/'vendor/winit/src'
    event_loop=winit/'platform_impl/windows/event_loop.rs'
    event_loop.write_text(instrument_winit(event_loop.read_text(encoding='utf-8')),encoding='utf-8')
    with (winit/'lib.rs').open('a',encoding='utf-8') as f:
        f.write(store)
    frame.write_text(instrument(frame.read_text(encoding='utf-8')), encoding='utf-8')
    print('Recording only caption lifecycles in the disposable Windows job')
