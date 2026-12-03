use crate::Shot;
use crate::list::{client_size, handle};
use std::mem::size_of;
use std::sync::{Once, mpsc};
use std::time::{Duration, Instant};
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::IsIconic;
use windows::core::{Interface, factory};

/// Captures one window through Windows Graphics Capture. Works while other windows cover the game,
/// but not while it is minimised.
///
/// Windows hands out frames in order and stops making new ones while nobody takes them. Taking them
/// only when asked would give pictures that are one request old, so a thread takes every frame as it
/// arrives and keeps the newest.
pub struct Capturer {
    ask: mpsc::Sender<Ask>,
}

struct Ask {
    timeout: Duration,
    answer: mpsc::Sender<Result<Shot, String>>,
}

/// How often frames are taken. Games draw 60 or fewer per second.
const TAKE_EVERY: Duration = Duration::from_millis(10);

impl Capturer {
    pub fn open(id: i64) -> Result<Capturer, String> {
        let (ask, asked) = mpsc::channel::<Ask>();
        let (ready, is_ready) = mpsc::channel();
        std::thread::spawn(move || {
            // Everything that belongs to the capture lives on this thread.
            let mut source = match Source::open(id) {
                Ok(s) => s,
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            let _ = ready.send(Ok(()));
            loop {
                match asked.recv_timeout(TAKE_EVERY) {
                    Ok(a) => {
                        let _ = a.answer.send(source.grab(a.timeout));
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // Problems show up at the next request.
                        let _ = source.take();
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        is_ready.recv().map_err(|_| "The capture could not start.".to_string())??;
        Ok(Capturer { ask })
    }

    /// The window as it looks now. Waits for the first picture for up to `timeout`.
    pub fn grab(&mut self, timeout: Duration) -> Result<Shot, String> {
        let (answer, got) = mpsc::channel();
        self.ask.send(Ask { timeout, answer }).map_err(|_| "The capture stopped.".to_string())?;
        got.recv().map_err(|_| "The capture stopped.".to_string())?
    }
}

/// The capture itself. Used by one thread only.
struct Source {
    id: i64,
    hwnd: HWND,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    pool_size: SizeInt32,
    /// A copy of the newest frame. The frames themselves go back to Windows right away.
    newest: Option<ID3D11Texture2D>,
    /// The window has another size than this capture was made for.
    resized: bool,
    /// Restarts in a row because of the size.
    restarts: u32,
    /// How much a picture of this window differs from the window's size even when all is well.
    usual: (i32, i32),
}

fn text(step: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{step}: {} ({:#010x})", e.message().trim(), e.code().0)
}

impl Source {
    fn open(id: i64) -> Result<Source, String> {
        let hwnd = handle(id)?;
        if unsafe { IsIconic(hwnd) }.as_bool() {
            return Err("The game is minimised. Open its window first; it may stay behind other windows.".into());
        }
        // Capturing needs COM for as long as Windows works on it in the background, which is longer
        // than this thread lives. So it stays on for the whole program.
        static COM: Once = Once::new();
        COM.call_once(|| {
            let _ = unsafe { CoIncrementMTAUsage() };
        });
        let (device, context) = make_device().map_err(text("Can't start Direct3D"))?;
        let winrt_device: IDirect3DDevice = (|| -> windows::core::Result<IDirect3DDevice> {
            let dxgi: IDXGIDevice = device.cast()?;
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()
        })()
        .map_err(text("Can't start Direct3D"))?;
        let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .and_then(|f| unsafe { f.CreateForWindow(hwnd) })
            .map_err(text("Windows won't capture this window"))?;
        let pool_size = item.Size().map_err(text("Can't read the window size"))?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt_device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, pool_size)
            .map_err(text("Can't prepare the capture"))?;
        let session = pool.CreateCaptureSession(&item).map_err(text("Can't prepare the capture"))?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false); // only newer Windows versions can hide the yellow border
        session.StartCapture().map_err(text("Can't start the capture"))?;
        Ok(Source { id, hwnd, device, context, pool, session, pool_size, newest: None, resized: false, restarts: 0, usual: (0, 0) })
    }

    /// Takes all waiting frames and keeps a copy of the newest.
    fn take(&mut self) -> Result<(), String> {
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            let size = frame.ContentSize().map_err(text("Can't read the picture"))?;
            if size != self.pool_size {
                let _ = frame.Close();
                self.resized = true;
                return Ok(());
            }
            let res = self.keep(&frame);
            let _ = frame.Close();
            res?;
        }
        Ok(())
    }

    fn keep(&mut self, frame: &Direct3D11CaptureFrame) -> Result<(), String> {
        let texture: ID3D11Texture2D = frame
            .Surface()
            .and_then(|s| s.cast::<IDirect3DDxgiInterfaceAccess>())
            .and_then(|a| unsafe { a.GetInterface() })
            .map_err(text("Can't read the picture"))?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        let same = self.newest.as_ref().is_some_and(|n| {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            unsafe { n.GetDesc(&mut d) };
            (d.Width, d.Height) == (desc.Width, desc.Height)
        });
        if !same {
            desc = D3D11_TEXTURE2D_DESC { MipLevels: 1, ArraySize: 1, Usage: D3D11_USAGE_DEFAULT, BindFlags: 0, CPUAccessFlags: 0, MiscFlags: 0, ..desc };
            let mut copy = None;
            unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut copy)) }.map_err(text("Can't copy the picture"))?;
            self.newest = copy;
        }
        if let Some(n) = &self.newest {
            unsafe { self.context.CopyResource(n, &texture) };
        }
        Ok(())
    }

    fn grab(&mut self, timeout: Duration) -> Result<Shot, String> {
        let start = Instant::now();
        loop {
            if unsafe { IsIconic(self.hwnd) }.as_bool() {
                return Err("The game is minimised. Open its window first; it may stay behind other windows.".into());
            }
            self.take()?;
            if let Some(n) = self.newest.clone() {
                let off = self.difference(&n);
                let odd = (off.0 - self.usual.0).abs() > 2 || (off.1 - self.usual.1).abs() > 2;
                if !odd && !self.resized {
                    self.restarts = 0;
                    return self.shot(&n, start);
                }
                if odd && !self.resized && self.restarts >= 2 {
                    // Restarting does not help, so this is how this window is.
                    self.usual = off;
                    return self.shot(&n, start);
                }
            }
            // A picture of the new size may be on its way. A window that stands still sends none,
            // but a new capture always starts with one.
            let wait = if self.newest.is_some() || self.resized { Duration::from_millis(150) } else { timeout };
            if start.elapsed() > wait && (self.resized || self.newest.is_some()) && self.restarts < 4 {
                let mut again = Source::open(self.id)?;
                again.restarts = self.restarts + 1;
                again.usual = self.usual;
                *self = again;
            } else if start.elapsed() > timeout {
                return Err("The game window sent no picture. Make sure it is open and not minimised.".into());
            }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    fn shot(&self, n: &ID3D11Texture2D, start: Instant) -> Result<Shot, String> {
        let (width, height, bgra) = self.read(n)?;
        Ok(Shot { width, height, bgra, ms: start.elapsed().as_secs_f64() * 1e3 })
    }

    /// How much bigger the window is than its picture.
    fn difference(&self, n: &ID3D11Texture2D) -> (i32, i32) {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { n.GetDesc(&mut d) };
        match frame_bounds(self.hwnd) {
            Ok(r) => (r.right - r.left - d.Width as i32, r.bottom - r.top - d.Height as i32),
            Err(_) => self.usual,
        }
    }

    /// Copies the client area into normal memory.
    fn read(&self, texture: &ID3D11Texture2D) -> Result<(u32, u32, Vec<u8>), String> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        let (x, y, w, h) = client_area(self.hwnd, desc.Width, desc.Height)?;
        desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..desc
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.device.CreateTexture2D(&desc, None, Some(&mut staging)).map_err(text("Can't copy the picture"))?;
            let staging = staging.ok_or("Can't copy the picture.")?;
            let area = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
            self.context.CopySubresourceRegion(&staging, 0, 0, 0, 0, texture, 0, Some(&area));
            self.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map)).map_err(text("Can't copy the picture"))?;
            let row = w as usize * 4;
            let mut out = vec![0u8; row * h as usize];
            for (i, line) in out.chunks_exact_mut(row).enumerate() {
                let src = (map.pData as *const u8).add(i * map.RowPitch as usize);
                std::ptr::copy_nonoverlapping(src, line.as_mut_ptr(), row);
            }
            self.context.Unmap(&staging, 0);
            Ok((w, h, out))
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// The visible window on the screen, which is what gets captured.
fn frame_bounds(hwnd: HWND) -> Result<RECT, String> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32) }
        .map_err(text("Can't read the window position"))?;
    Ok(r)
}

/// Where the client area sits inside a captured picture of the whole window.
fn client_area(hwnd: HWND, pic_w: u32, pic_h: u32) -> Result<(u32, u32, u32, u32), String> {
    let (cw, ch) = client_size(hwnd);
    let mut origin = POINT::default();
    let _ = unsafe { ClientToScreen(hwnd, &mut origin) };
    let frame = frame_bounds(hwnd)?;
    let x = (origin.x - frame.left).clamp(0, pic_w.saturating_sub(1) as i32) as u32;
    let y = (origin.y - frame.top).clamp(0, pic_h.saturating_sub(1) as i32) as u32;
    let (w, h) = (cw.min(pic_w - x), ch.min(pic_h - y));
    if w == 0 || h == 0 {
        return Err("The game window has no visible area.".into());
    }
    Ok((x, y, w, h))
}

fn make_device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let create = |kind| unsafe {
        let (mut d, mut c) = (None, None);
        D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))?;
        Ok((d.expect("set on success"), c.expect("set on success")))
    };
    create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_: windows::core::Error| create(D3D_DRIVER_TYPE_WARP))
}

/// Opens a capture, takes one picture and closes it again.
pub fn capture_once(id: i64) -> Result<Shot, String> {
    let start = Instant::now();
    let mut shot = Capturer::open(id)?.grab(Duration::from_secs(3))?;
    shot.ms = start.elapsed().as_secs_f64() * 1e3;
    Ok(shot)
}
