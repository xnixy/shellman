//! Desktop duplication: one frame of each monitor, read back from the GPU.
//!
//! The capturer lives as long as the resident process and keeps a Direct3D device per graphics
//! adapter, made on first use (making one costs tens of milliseconds, which a snip should not
//! wait for). The duplication itself is made per snip and dropped straight after: one left open
//! keeps the compositor copying every frame for nobody. A device lost to a driver update or a
//! reset is made again on the next snip.
//!
//! The first frame a new duplication gives is the whole desktop as it is. An HDR monitor's is
//! asked for as half floats (`DuplicateOutput1`), any other's as 8-bit BGRA.

use super::hdr;
use super::rotate::{self, Turn};
use super::Shot;
use crate::bitmap::Bitmap;
use crate::geom::Screen;
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput, IDXGIOutput1, IDXGIOutput5, IDXGIOutputDuplication,
    IDXGIResource, DXGI_OUTDUPL_FRAME_INFO,
};

/// One adapter's device, kept between snips.
struct Device {
    luid: (u32, i32),
    device: ID3D11Device,
    context: ID3D11DeviceContext,
}

#[derive(Default)]
pub struct Capturer {
    devices: Vec<Device>,
}

/// How long to wait for a frame. The first frame of a new duplication is there at once; this is
/// only a guard against a monitor that never answers (asleep, being switched).
const FRAME_WAIT_MS: u32 = 250;
/// How many frames a capture takes at most, looking for one with the desktop's picture.
const FRAME_TRIES: u32 = 10;

impl Capturer {
    /// Every monitor of `screens` (with its SDR white when HDR is on), in that order. A monitor
    /// that cannot be read (protected content, a mode change under way) gets no shot; when that
    /// is all of them, the devices are made again and everything tried once more.
    pub fn grab(&mut self, screens: &[(Screen, Option<f32>)]) -> Vec<Shot> {
        let shots = self.grab_once(screens);
        if shots.is_empty() && !screens.is_empty() {
            self.devices.clear();
            return self.grab_once(screens);
        }
        shots
    }

    fn grab_once(&mut self, screens: &[(Screen, Option<f32>)]) -> Vec<Shot> {
        let outputs = match outputs() {
            Ok(o) => o,
            Err(e) => {
                log(&format!("no DXGI outputs: {e}"));
                return Vec::new();
            }
        };
        let mut shots = Vec::new();
        for (screen, white) in screens {
            let Some((adapter, output)) = outputs.iter().find(|(_, _, name)| *name == screen.device).map(|(a, o, _)| (a, o)) else {
                log(&format!("{} has no DXGI output", screen.device));
                continue;
            };
            let device = match self.device(adapter) {
                Ok(d) => d,
                Err(e) => {
                    log(&format!("no device for {}: {e}", screen.device));
                    continue;
                }
            };
            match grab_output(device, output, *white) {
                Ok(image) if image.width as i32 == screen.rect.width() && image.height as i32 == screen.rect.height() => {
                    shots.push(Shot { screen: screen.clone(), image });
                }
                Ok(image) => log(&format!("{} came out {:?}, not {:?}", screen.device, image, screen.rect)),
                Err(e) => log(&format!("{}: {e}", screen.device)),
            }
        }
        shots
    }

    /// The device for `adapter`, made the first time it is asked for.
    fn device(&mut self, adapter: &IDXGIAdapter1) -> windows::core::Result<&Device> {
        let desc = unsafe { adapter.GetDesc1()? };
        let luid = (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart);
        if let Some(i) = self.devices.iter().position(|d| d.luid == luid) {
            return Ok(&self.devices[i]);
        }
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let (Some(device), Some(context)) = (device, context) else {
            return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL));
        };
        self.devices.push(Device { luid, device, context });
        Ok(self.devices.last().expect("just pushed"))
    }

    /// Make every device now, so the first snip does not wait for them.
    pub fn warm_up(&mut self) {
        if let Ok(outputs) = outputs() {
            for (adapter, _, _) in &outputs {
                let _ = self.device(adapter);
            }
        }
    }
}

/// Every output on the desktop with its adapter and its GDI device name.
fn outputs() -> windows::core::Result<Vec<(IDXGIAdapter1, IDXGIOutput, String)>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    let mut out = Vec::new();
    for a in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(a) }) else { break };
        for o in 0.. {
            let Ok(output) = (unsafe { adapter.EnumOutputs(o) }) else { break };
            let desc = unsafe { output.GetDesc()? };
            if !desc.AttachedToDesktop.as_bool() {
                continue;
            }
            let len = desc.DeviceName.iter().position(|&c| c == 0).unwrap_or(desc.DeviceName.len());
            out.push((adapter.clone(), output, String::from_utf16_lossy(&desc.DeviceName[..len])));
        }
    }
    Ok(out)
}

/// The duplication: half floats where HDR is on (with `DuplicateOutput1`, Windows 10 1703 on),
/// else 8-bit BGRA.
fn duplicate(device: &Device, output: &IDXGIOutput, hdr: bool) -> windows::core::Result<IDXGIOutputDuplication> {
    if let Ok(o5) = output.cast::<IDXGIOutput5>() {
        let formats: &[DXGI_FORMAT] =
            if hdr { &[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM] } else { &[DXGI_FORMAT_B8G8R8A8_UNORM] };
        if let Ok(d) = unsafe { o5.DuplicateOutput1(&device.device, 0, formats) } {
            return Ok(d);
        }
    }
    unsafe { output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device.device) }
}

fn grab_output(device: &Device, output: &IDXGIOutput, white: Option<f32>) -> Result<Bitmap, String> {
    let dup = duplicate(device, output, white.is_some()).map_err(e("duplicate"))?;
    let desc = unsafe { dup.GetDesc() };
    let turn = Turn::from_dxgi(desc.Rotation.0);
    let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
    let mut resource: Option<IDXGIResource> = None;
    // A new duplication's first frame is the pointer's alone (`LastPresentTime` 0, a black
    // texture: measured on 26300, every monitor); the desktop's picture follows 5 to 10 ms later.
    // While the pointer moves, a few more pointer-only frames can come first. Take frames until
    // one has the picture.
    for attempt in 0..FRAME_TRIES {
        resource = None;
        unsafe { dup.AcquireNextFrame(FRAME_WAIT_MS, &mut info, &mut resource) }.map_err(e("frame"))?;
        if info.LastPresentTime != 0 || attempt + 1 == FRAME_TRIES {
            break;
        }
        unsafe {
            let _ = dup.ReleaseFrame();
        }
    }
    let result = (|| {
        let texture: ID3D11Texture2D = resource.ok_or("no frame")?.cast().map_err(e("texture"))?;
        read_back(device, &texture, turn, white)
    })();
    unsafe {
        let _ = dup.ReleaseFrame();
    }
    result
}

/// Copies the frame to memory the CPU can read, and from there into a bitmap the right way up.
fn read_back(device: &Device, texture: &ID3D11Texture2D, turn: Turn, white: Option<f32>) -> Result<Bitmap, String> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { texture.GetDesc(&mut desc) };
    let half = desc.Format == DXGI_FORMAT_R16G16B16A16_FLOAT;
    if !half && desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
        return Err(format!("unexpected format {:?}", desc.Format));
    }
    let staging_desc = D3D11_TEXTURE2D_DESC {
        Width: desc.Width,
        Height: desc.Height,
        MipLevels: 1,
        ArraySize: 1,
        Format: desc.Format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut staging = None;
    unsafe { device.device.CreateTexture2D(&staging_desc, None, Some(&mut staging)) }.map_err(e("staging"))?;
    let staging = staging.ok_or("no staging texture")?;
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        device.context.CopyResource(&staging, texture);
        device.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map_err(e("map"))?;
    }
    let (pw, ph) = (desc.Width, desc.Height);
    let pitch = mapped.RowPitch as usize;
    let bpp = if half { 8 } else { 4 };
    // SAFETY: the mapping is `RowPitch` bytes a row for `Height` rows until `Unmap` below.
    let panel = unsafe { std::slice::from_raw_parts(mapped.pData as *const u8, pitch * ph as usize) };
    let (w, h) = if turn.swaps() { (ph, pw) } else { (pw, ph) };
    let table = half.then(|| hdr::table(white.unwrap_or(1.0)));
    let bgra = if turn == Turn::None {
        let mut out = vec![0u8; w as usize * h as usize * 4];
        for (y, row) in out.chunks_exact_mut(w as usize * 4).enumerate() {
            let src = &panel[y * pitch..y * pitch + w as usize * bpp];
            match &table {
                Some(t) => hdr::convert_row(src, row, t),
                None => row.copy_from_slice(src),
            }
        }
        out
    } else {
        rotate::unturn(turn, panel, pitch, bpp, (w, h), |s, d| match &table {
            Some(t) => hdr::convert_row(s, d, t),
            None => d.copy_from_slice(s),
        })
    };
    unsafe { device.context.Unmap(&staging, 0) };
    let mut bitmap = Bitmap { width: w, height: h, bgra };
    if !half {
        // The desktop's alpha is not meaningful (often 0 under DirectComposition content): a
        // capture of the screen is opaque.
        for px in bitmap.bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }
    Ok(bitmap)
}

/// A Windows error as text, with what was being done.
fn e(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |err| format!("{what}: {err}")
}

/// Capture problems go to the timing log, when it is on (`SHELLMAN_TIMING=1`).
fn log(what: &str) {
    shellman_core::timing::mark_with("capture failed", || what.to_owned());
}
