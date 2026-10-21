//! The `dxgi` app side, exactly as protocol §4 says: open each name with
//! `OpenSharedResourceByName`, acquire its keyed mutex with key 0, write,
//! release with key 1. Untested on real Windows.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device1,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIKeyedMutex,
};
use windows::core::{HSTRING, Interface};

use super::{App, bgra};
use crate::DXGI;

/// Draw frame `seq`'s pattern into the shared texture `name`, of `width ×
/// height`, under its keyed mutex.
pub fn draw(name: &str, width: u32, height: u32, seq: u64) {
    let mut device = None;
    let mut context = None;
    // SAFETY: the out pointers are valid for the call.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .expect("D3D11CreateDevice");
    let device: ID3D11Device1 = device.expect("a device").cast().expect("ID3D11Device1");
    let context = context.expect("a context");
    let access = DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0;
    // SAFETY: opens a named shared texture for read and write.
    let texture: ID3D11Texture2D =
        unsafe { device.OpenSharedResourceByName(&HSTRING::from(name), access) }
            .expect("OpenSharedResourceByName");
    let mutex: IDXGIKeyedMutex = texture.cast().expect("IDXGIKeyedMutex");
    let pitch = width * 4;
    let pixels: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| bgra(x, y, seq)))
        .collect();
    // SAFETY: the mutex is live; key 0 is the app's.
    unsafe { mutex.AcquireSync(0, 1000) }.expect("acquire key 0");
    // SAFETY: `pixels` holds `pitch × height` bytes for the whole texture.
    unsafe { context.UpdateSubresource(&texture, 0, None, pixels.as_ptr().cast(), pitch, 0) };
    // SAFETY: hands the texture to the host with key 1.
    unsafe { mutex.ReleaseSync(1) }.expect("release key 1");
}

/// A whole app, as a launched child runs it: hello, draw frame 1 into
/// slot 0, show it and leave.
pub fn run() {
    let (mut app, welcome) = App::from_env(&[DXGI]);
    let number = |name: &str| welcome[name].as_u64().unwrap_or_default();
    let name = welcome["names"][0].as_str().unwrap_or_default().to_owned();
    draw(&name, number("width") as u32, number("height") as u32, 1);
    app.show_and_leave(0, 1, number("generation"));
}
