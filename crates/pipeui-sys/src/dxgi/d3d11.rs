//! The real [`Shared`] on Windows: a D3D11 device, one named shared
//! texture with a keyed mutex per slot, and a staging texture to read
//! through. Untested on real Windows.

use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, S_OK};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX, D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice,
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIKeyedMutex, IDXGIResource1,
};
use windows::core::{Interface, PCWSTR};

use super::Shared;

/// How long `frame` waits for the app to release a slot with key 1, in
/// milliseconds.
const ACQUIRE_MS: u32 = 1000;

/// One slot's shared texture.
struct Slot {
    /// The texture.
    texture: ID3D11Texture2D,
    /// Its keyed mutex.
    mutex: IDXGIKeyedMutex,
    /// The named NT handle; the name lives while it is open.
    handle: HANDLE,
}

impl Drop for Slot {
    fn drop(&mut self) {
        // SAFETY: `handle` came from CreateSharedHandle and is closed once,
        // here.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

/// The D3D11 side of `dxgi`: a device, one named shared texture with a
/// keyed mutex per slot, and a staging texture to read through.
pub struct D3d11 {
    /// The device.
    device: ID3D11Device,
    /// Its immediate context, used from the view's thread only.
    context: ID3D11DeviceContext,
    /// The current generation's slots.
    slots: Vec<Slot>,
    /// Where a slot is copied to be read.
    staging: Option<ID3D11Texture2D>,
    /// The current generation's height.
    height: u32,
}

// SAFETY: the device is free-threaded (created without
// D3D11_CREATE_DEVICE_SINGLETHREADED), and the immediate context, which is
// not, is only ever used by whichever single thread owns this value.
unsafe impl Send for D3d11 {}

impl D3d11 {
    /// A device on the default hardware adapter, with BGRA support.
    pub fn new() -> Result<Self, String> {
        let mut device = None;
        let mut context = None;
        // SAFETY: the out pointers are valid for the call, and every other
        // argument is a plain value.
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
        .map_err(|error| format!("D3D11CreateDevice failed: {error}"))?;
        match (device, context) {
            (Some(device), Some(context)) => Ok(Self {
                device,
                context,
                slots: Vec::new(),
                staging: None,
                height: 0,
            }),
            _ => Err("D3D11CreateDevice returned no device".to_owned()),
        }
    }

    /// A texture of `width × height` BGRA8 with `usage`, bind, CPU and misc
    /// flags.
    fn texture(&self, desc: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D, String> {
        let mut texture = None;
        // SAFETY: `desc` is a complete texture description and the out
        // pointer is valid for the call.
        unsafe { self.device.CreateTexture2D(desc, None, Some(&mut texture)) }
            .map_err(|error| format!("CreateTexture2D failed: {error}"))?;
        texture.ok_or_else(|| "CreateTexture2D returned no texture".to_owned())
    }

    /// One named, keyed-mutex shared slot.
    fn slot(&self, desc: &D3D11_TEXTURE2D_DESC, name: &str) -> Result<Slot, String> {
        let texture = self.texture(desc)?;
        let resource: IDXGIResource1 = texture.cast().map_err(|error| error.to_string())?;
        let mutex: IDXGIKeyedMutex = texture.cast().map_err(|error| error.to_string())?;
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let access = DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0;
        // SAFETY: `wide` is a NUL-terminated UTF-16 name that outlives the
        // call; no security attributes means the default (this user).
        let handle = unsafe { resource.CreateSharedHandle(None, access, PCWSTR(wide.as_ptr())) }
            .map_err(|error| format!("CreateSharedHandle({name}) failed: {error}"))?;
        Ok(Slot {
            texture,
            mutex,
            handle,
        })
    }
}

/// A BGRA8 texture description.
fn desc(width: u32, height: u32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: 0,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    }
}

impl Shared for D3d11 {
    fn create(&mut self, width: u32, height: u32, names: &[String]) -> Result<(), String> {
        self.slots.clear();
        self.staging = None;
        let shared = D3D11_TEXTURE2D_DESC {
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0).cast_unsigned(),
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0
                | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0)
                .cast_unsigned(),
            ..desc(width, height)
        };
        let staging = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
            ..desc(width, height)
        };
        let slots = names
            .iter()
            .map(|name| self.slot(&shared, name))
            .collect::<Result<Vec<_>, _>>()?;
        self.staging = Some(self.texture(&staging)?);
        self.slots = slots;
        self.height = height;
        Ok(())
    }

    fn read(&mut self, slot: u32, out: &mut Vec<u8>) -> Result<u32, String> {
        let (Some(shared), Some(staging)) = (self.slots.get(slot as usize), &self.staging) else {
            return Err(format!("slot {slot} has no shared texture"));
        };
        // SAFETY: a plain vtable call on a live keyed mutex. It is called
        // through the vtable because the wrapper reads WAIT_TIMEOUT, a
        // success code, as Ok.
        let acquired = unsafe {
            (Interface::vtable(&shared.mutex).AcquireSync)(
                Interface::as_raw(&shared.mutex),
                1,
                ACQUIRE_MS,
            )
        };
        if acquired != S_OK {
            return Err(format!(
                "slot {slot}'s keyed mutex wasn't released with key 1 within {ACQUIRE_MS} ms \
                 ({acquired:?}): release it with key 1 before sending frame"
            ));
        }
        // SAFETY: both textures are live, the same size and format, and the
        // keyed mutex is held.
        unsafe { self.context.CopyResource(staging, &shared.texture) };
        // SAFETY: the mutex was acquired above, on this thread.
        unsafe { shared.mutex.ReleaseSync(0) }.map_err(|error| error.to_string())?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the staging texture is CPU-readable, and `mapped` is a
        // valid out pointer.
        unsafe {
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .map_err(|error| format!("Map failed: {error}"))?;
        let len = mapped.RowPitch as usize * self.height as usize;
        // SAFETY: while mapped, pData points at RowPitch × height readable
        // bytes.
        let bytes = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len) };
        out.clear();
        out.extend_from_slice(bytes);
        // SAFETY: unmaps what was mapped above.
        unsafe { self.context.Unmap(staging, 0) };
        Ok(mapped.RowPitch)
    }
}
