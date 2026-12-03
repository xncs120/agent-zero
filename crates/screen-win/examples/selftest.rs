//! Checks capture, search and clicking against a small window of its own.
//!
//! By default it neither takes the focus nor moves the mouse. `--real-click` also tests the normal
//! click, which does both for a moment. `--hold <seconds>` only keeps the window open, behind other
//! windows, and reports clicks that arrive. `--game <seconds>` makes the window a small pretend game
//! with battles, an auto-battle switch and a popup. Use these to try the app without a game.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    std::process::exit(win::run());
}

#[cfg(windows)]
mod win {
    use engine::{Frame, Layout, Look, Matcher, Rect, Target, save_crop, save_rgba};
    use screen_win::{Capturer, ClickMethod, capture_once, click, is_elevated, list_windows, window_info};
    use std::sync::atomic::{AtomicI32, AtomicIsize, AtomicU32, Ordering::SeqCst};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, HBRUSH,
        InvalidateRect, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, TextOutW, UpdateWindow,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    static CLICK_X: AtomicI32 = AtomicI32::new(-1);
    static CLICK_Y: AtomicI32 = AtomicI32::new(-1);
    static UPS: AtomicI32 = AtomicI32::new(0);
    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    static SHADE: AtomicU32 = AtomicU32::new(0);

    fn fill(dc: windows::Win32::Graphics::Gdi::HDC, x: i32, y: i32, w: i32, h: i32, c: u32) {
        unsafe {
            let b = CreateSolidBrush(COLORREF(c));
            FillRect(dc, &RECT { left: x, top: y, right: x + w, bottom: y + h }, HBRUSH(b.0));
            let _ = DeleteObject(b.into());
        }
    }

    fn paint(hwnd: HWND) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let (w, h) = (r.right, r.bottom);
            if w == 0 || h == 0 {
                let _ = EndPaint(hwnd, &ps);
                return;
            }
            fill(dc, 0, 0, w, h, 0x00302820);
            let mut s: u32 = 12345;
            let mut rnd = |n: u32| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                (s >> 8) % n
            };
            for _ in 0..60 {
                fill(dc, rnd(w as u32) as i32, rnd(h as u32) as i32, 10 + rnd(70) as i32, 8 + rnd(40) as i32, rnd(0xffffff));
            }
            // the "button"
            fill(dc, 380, 220, 150, 44, 0x00c08020);
            fill(dc, 384, 224, 142, 36, 0x00402008);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00ffffff));
            let text: Vec<u16> = "Start battle".encode_utf16().collect();
            let _ = TextOutW(dc, 410, 233, &text);
            // A plain strip whose blue changes when asked.
            fill(dc, 4, h / 2 - 20, 20, 40, (SHADE.load(SeqCst) * 20) << 16);
            // One pixel wide lines along the edges: top red, bottom green, left blue, right yellow
            // (COLORREF is 0x00bbggrr). Windows 11 rounds the corners, so those are not checked.
            fill(dc, 0, 0, w, 1, 0x0000ff);
            fill(dc, 0, h - 1, w, 1, 0x00ff00);
            fill(dc, 0, 1, 1, h - 2, 0xff0000);
            fill(dc, w - 1, 1, 1, h - 2, 0x00ffff);
            let _ = EndPaint(hwnd, &ps);
        }
    }

    // ---------------------------------------------------------------- the pretend game

    /// Name, place and colour (0x00bbggrr) of everything that can show.
    const BUTTONS: [(&str, [i32; 4], u32); 5] = [
        ("Start", [40, 300, 150, 40], 0x00a06020),
        ("Auto off", [500, 10, 120, 36], 0x00303090),
        ("Again", [400, 300, 110, 40], 0x00208040),
        ("Leave", [250, 300, 110, 40], 0x00604060),
        ("Reconnect", [245, 160, 150, 44], 0x001060c0),
    ];

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Scene {
        /// Everything at once, for cutting out images.
        Gallery,
        Title,
        Battle,
        Victory,
        Left,
    }
    struct Game {
        scene: Scene,
        auto: bool,
        popup: bool,
        /// Tenths of a second until the battle is won.
        left: i32,
        won: i32,
        wrong: i32,
    }
    static GAME: std::sync::Mutex<Option<Game>> = std::sync::Mutex::new(None);

    impl Game {
        fn shown(&self) -> Vec<&'static str> {
            match self.scene {
                _ if self.popup => vec!["Reconnect"],
                Scene::Gallery => BUTTONS.iter().map(|b| b.0).collect(),
                Scene::Title => vec!["Start"],
                Scene::Battle if !self.auto => vec!["Auto off"],
                Scene::Victory => vec!["Again", "Leave"],
                _ => vec![],
            }
        }
        fn click(&mut self, x: i32, y: i32) {
            let hit = BUTTONS.iter().find(|b| self.shown().contains(&b.0) && x >= b.1[0] && y >= b.1[1] && x < b.1[0] + b.1[2] && y < b.1[1] + b.1[3]);
            match (self.scene, hit.map(|b| b.0)) {
                (_, Some("Reconnect")) if self.popup => self.popup = false,
                (Scene::Gallery, Some("Reconnect")) => self.scene = Scene::Title,
                _ if self.popup => {} // the popup swallows everything else
                (Scene::Title, Some("Start")) | (Scene::Victory, Some("Again")) => {
                    self.scene = Scene::Battle;
                    self.left = 25;
                    self.auto &= self.won != 2; // forgets the setting once
                    self.popup = self.won == 1; // and loses the connection once
                }
                (Scene::Victory, Some("Leave")) => self.scene = Scene::Left,
                _ => self.wrong += 1,
            }
        }
        fn key(&mut self, vk: usize) {
            match (vk as u8, self.scene) {
                (b'V', Scene::Battle) if !self.popup && !self.auto => self.auto = true,
                _ if self.popup => {}
                _ => self.wrong += 1,
            }
        }
        fn tick(&mut self) {
            if self.scene == Scene::Battle && self.auto && !self.popup {
                self.left -= 1;
                if self.left <= 0 {
                    self.won += 1;
                    self.scene = Scene::Victory;
                }
            }
        }
    }

    fn paint_game(hwnd: HWND, g: &Game) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let screen = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            // Drawn off screen first, so that it never flickers.
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, r.right.max(1), r.bottom.max(1));
            let before = SelectObject(dc, bitmap.into());
            let back = [0x00402818u32, 0x00503020, 0x00284030, 0x00304050, 0x00202020][g.scene as usize];
            fill(dc, 0, 0, r.right, r.bottom, back);
            if g.scene == Scene::Battle {
                fill(dc, 100, 100, 440 * (25 - g.left) / 25, 14, 0x0000c0c0);
            }
            let font = CreateFontW(24, 0, 0, 0, 700, 0, 0, 0, Default::default(), Default::default(), Default::default(), Default::default(), 0, w!("Segoe UI"));
            let old = SelectObject(dc, font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00ffffff));
            for (name, [x, y, w, h], colour) in BUTTONS {
                if g.shown().contains(&name) {
                    fill(dc, x, y, w, h, colour);
                    fill(dc, x + 3, y + 3, w - 6, 3, 0x00ffffff);
                    let text: Vec<u16> = name.encode_utf16().collect();
                    let _ = TextOutW(dc, x + 14, y + 8, &text);
                }
            }
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
            let _ = BitBlt(screen, 0, 0, r.right, r.bottom, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(hwnd, &ps);
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if let Ok(mut g) = GAME.lock()
            && let Some(g) = &mut *g
        {
            let done = match msg {
                WM_PAINT => {
                    paint_game(hwnd, g);
                    true
                }
                WM_LBUTTONDOWN => {
                    g.click((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
                    true
                }
                WM_KEYDOWN => {
                    g.key(wp.0);
                    true
                }
                WM_TIMER => {
                    g.tick();
                    true
                }
                _ => false,
            };
            if done {
                if msg != WM_PAINT {
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                }
                return LRESULT(0);
            }
        }
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                paint(hwnd);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                CLICK_X.store((lp.0 & 0xffff) as i16 as i32, SeqCst);
                CLICK_Y.store(((lp.0 >> 16) & 0xffff) as i16 as i32, SeqCst);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                UPS.fetch_add(1, SeqCst);
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    fn resize(hwnd: HWND, cw: i32, ch: i32) {
        unsafe {
            let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
            let mut r = RECT { left: 0, top: 0, right: cw, bottom: ch };
            let _ = AdjustWindowRectEx(&mut r, style, false, WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32));
            let _ = SetWindowPos(hwnd, None, 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
    }

    struct Report(i32);
    impl Report {
        fn check(&mut self, name: &str, ok: bool, detail: String) {
            println!("{} {name}: {detail}", if ok { "ok  " } else { "FAIL" });
            self.0 += !ok as i32;
        }
    }

    /// The middle pixel of each edge, then the pixel just inside it.
    fn edges(shot: &screen_win::Shot) -> (Vec<[u8; 3]>, Vec<[u8; 3]>) {
        let (w, h) = (shot.width as usize, shot.height as usize);
        let at = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            [shot.bgra[i + 2], shot.bgra[i + 1], shot.bgra[i]]
        };
        (vec![at(w / 2, 0), at(w / 2, h - 1), at(0, h / 2), at(w - 1, h / 2)], vec![at(w / 2, 1), at(w / 2, h - 2), at(1, h / 2), at(w - 2, h / 2)])
    }
    fn exact(shot: &screen_win::Shot) -> bool {
        let want = vec![[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];
        let (on, inside) = edges(shot);
        on == want && inside.iter().zip(&want).all(|(a, b)| a != b)
    }

    fn tests(real: bool) -> i32 {
        let mut r = Report(0);
        let id = WINDOW.load(SeqCst) as i64;
        let hwnd = HWND(id as isize as *mut _);
        let (front, mut mouse) = unsafe { (GetForegroundWindow(), POINT::default()) };
        let _ = unsafe { GetCursorPos(&mut mouse) };
        std::thread::sleep(Duration::from_millis(400));

        let info = window_info(id).unwrap();
        r.check("window info", (info.width, info.height) == (640, 360) && info.exe.contains("selftest"), format!("{}x{} {} elevated={:?}", info.width, info.height, info.exe, info.elevated));
        r.check("rights", info.elevated == Some(is_elevated()), format!("this process elevated={}", is_elevated()));
        let others = list_windows();
        r.check("window list", others.iter().all(|w| w.id != id), format!("{} other windows found, own window left out", others.len()));

        match capture_once(id) {
            Ok(shot) => {
                r.check("capture size", (shot.width, shot.height) == (640, 360), format!("{}x{} in {:.0} ms", shot.width, shot.height, shot.ms));
                r.check("capture is cut exactly to the game area", exact(&shot), format!("{:?}", edges(&shot).0));
                let dir = std::env::temp_dir().join("agent-zero-selftest");
                let frame = Frame::new(&shot.bgra, shot.width, shot.height, shot.width as usize * 4, Layout::Bgra).unwrap();
                save_rgba(&dir.join("shot.png"), &frame.to_rgba(), shot.width, shot.height).unwrap();
                let rect = Rect { x: 380, y: 220, w: 150, h: 44 };
                let size = save_crop(&dir.join("shot.png"), rect, &dir.join("button.png"));
                r.check("cut out the button", size.is_ok(), format!("{size:?}"));
                let target = Target::load(&dir.join("button.png")).unwrap();
                let again = capture_once(id).unwrap();
                let f2 = Frame::new(&again.bgra, again.width, again.height, again.width as usize * 4, Layout::Bgra).unwrap();
                let (gray, size) = f2.to_work();
                let hit = Look::new(f2, &gray, size).find(&target, &mut Matcher::new(), None, 0.8, 4)[0];
                let near = (hit.x - 455.0).abs() < 1.5 && (hit.y - 242.0).abs() < 1.5;
                r.check("find the button", near && hit.is_sure(), format!("at {:.1},{:.1} score {:.3} colour {:.3}", hit.x, hit.y, hit.score, hit.colour));
                let res = click(id, hit.x.round() as i32, hit.y.round() as i32, Duration::from_millis(70), ClickMethod::Background);
                std::thread::sleep(Duration::from_millis(250));
                let got = (CLICK_X.load(SeqCst), CLICK_Y.load(SeqCst));
                r.check("background click arrives", res.is_ok() && got == (hit.x.round() as i32, hit.y.round() as i32) && UPS.load(SeqCst) == 1, format!("{res:?}, window got {got:?}"));
                std::fs::remove_dir_all(dir).ok();
            }
            Err(e) => r.check("capture", false, e),
        }

        let mut cap = Capturer::open(id).unwrap();
        let mut times = vec![];
        for _ in 0..20 {
            let t = Instant::now();
            cap.grab(Duration::from_secs(2)).unwrap();
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
        times.sort_by(f64::total_cmp);
        r.check("repeated captures", times[10] < 50.0, format!("median {:.2} ms, slowest {:.1} ms", times[10], times[19]));
        // Every picture must show the window as it is now, not as it was at the request before.
        let mut stale = 0;
        for i in 0..12u32 {
            SHADE.store(i, SeqCst);
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            std::thread::sleep(Duration::from_millis(250));
            let s = cap.grab(Duration::from_secs(2)).unwrap();
            let at = ((s.height / 2 * s.width + 10) * 4) as usize; // a plain strip on the left
            stale += (s.bgra[at] != (i * 20) as u8) as u32;
        }
        r.check("pictures are fresh", stale == 0, format!("{stale} of 12 were old"));
        for (i, (w, h)) in [(900, 500), (500, 300), (820, 460)].into_iter().enumerate() {
            resize(hwnd, w, h);
            // Also right after the change, when the new picture may not be there yet.
            std::thread::sleep(Duration::from_millis([400, 0, 60][i]));
            let s = cap.grab(Duration::from_secs(2)).unwrap();
            r.check("follows a window resize", (s.width, s.height) == (w as u32, h as u32) && exact(&s), format!("{}x{} {:?} in {:.0} ms", s.width, s.height, edges(&s).0, s.ms));
        }
        drop(cap);

        r.check("click outside is refused", click(id, 5000, 10, Duration::from_millis(70), ClickMethod::Background).is_err(), "ok".into());
        if real {
            UPS.store(0, SeqCst);
            let res = click(id, 450, 300, Duration::from_millis(70), ClickMethod::Normal);
            std::thread::sleep(Duration::from_millis(300));
            let got = (CLICK_X.load(SeqCst), CLICK_Y.load(SeqCst));
            r.check("normal click arrives", res.is_ok() && got == (450, 300) && UPS.load(SeqCst) == 1, format!("{res:?}, window got {got:?}"));
        }
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWMINNOACTIVE) };
        std::thread::sleep(Duration::from_millis(400));
        let res = capture_once(id).map(|s| (s.width, s.height));
        r.check("minimised window is reported", res.as_ref().is_err_and(|e| e.contains("minimised")), format!("{res:?}"));
        if !real {
            let mut now = POINT::default();
            let _ = unsafe { GetCursorPos(&mut now) };
            // The person at the PC may move the mouse or switch windows; only our own doing matters.
            let ours = unsafe { GetForegroundWindow() } == hwnd;
            r.check("did not take the focus", !ours, format!("foreground unchanged={}, mouse moved by {},{}", front == unsafe { GetForegroundWindow() }, now.x - mouse.x, now.y - mouse.y));
        }
        r.0
    }

    pub fn run() -> i32 {
        let real = std::env::args().any(|a| a == "--real-click");
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let inst = GetModuleHandleW(None).unwrap();
            let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("AgentZeroSelfTest"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap(), ..Default::default() };
            RegisterClassW(&class);
            let ex = if real { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE };
            let hwnd = CreateWindowExW(ex, w!("AgentZeroSelfTest"), w!("Agent Zero self test"), WS_OVERLAPPEDWINDOW, 40, 40, 300, 200, None, None, Some(inst.into()), None).unwrap();
            WINDOW.store(hwnd.0 as isize, SeqCst);
            resize(hwnd, 640, 360);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(hwnd);
            let args: Vec<String> = std::env::args().collect();
            let seconds = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)?.parse::<u64>().ok());
            let game = seconds("--game");
            let hold = game.or(seconds("--hold"));
            if game.is_some() {
                *GAME.lock().unwrap() = Some(Game { scene: Scene::Gallery, auto: false, popup: false, left: 0, won: 0, wrong: 0 });
                SetTimer(Some(hwnd), 1, 100, None);
            }
            if hold.is_some() {
                let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            let worker = std::thread::spawn(move || {
                let res = std::panic::catch_unwind(|| match hold {
                    Some(seconds) => {
                        std::thread::sleep(Duration::from_secs(seconds));
                        if let Some(g) = &*GAME.lock().unwrap() {
                            println!("game: won {}, wrong inputs {}, ended in {:?}", g.won, g.wrong, g.scene);
                        }
                        println!("clicks: {}, last at {},{}", UPS.load(SeqCst), CLICK_X.load(SeqCst), CLICK_Y.load(SeqCst));
                        0
                    }
                    None => tests(real),
                });
                let id = WINDOW.load(SeqCst);
                let _ = PostMessageW(Some(HWND(id as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                res.unwrap_or(99)
            });
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
            worker.join().unwrap_or(99)
        }
    }
}
