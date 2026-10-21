# pipeui live view protocol, v1

This spec is for **agents writing a client inside a user's app**, in any language. The client lets the app render live into a PolyWright panel (`live_view` element) and receive the user's input. PolyWright ships no client library: write the client from this page, then check it with `polywright surface-test -- <argv>`.

Design rule: **the required core is plain text over a socket and a shared file.** It needs no binary framing, no handle passing and no platform APIs beyond "open a socket" and "map a file". GPU sharing is an optional profile that only makes frames faster. If a profile fails, the host falls back to the core.

## 1. Discovery

PolyWright launches the app from a panel command, with these environment variables:

| Variable | Example | Meaning |
|---|---|---|
| `PIPEUI_VIEW` | `unix:/var/folders/…/T/pw-k3x9/s` or `pipe:\\.\pipe\pw-k3x9` | Where to connect. On macOS and Linux it is a Unix domain socket path; on Windows, a named pipe. |
| `PIPEUI_VIEW_TOKEN` | 64 hex chars | Proves the app is the one PolyWright launched. |
| `PIPEUI_VIEW_SIZE` | `1280x720@2` | The initial size in physical pixels, and the scale factor. |

If `PIPEUI_VIEW` is unset, the app is not running under PolyWright: run normally and do nothing from this spec. Under PolyWright the app should not open its own window. Render offscreen at the given size instead.

## 2. Messages

Each message is **one line of UTF-8 JSON** ending in `\n`, at most 64 KiB, with a `"t"` field naming its type. Ignore unknown types and unknown fields; that is how minor versions stay compatible. Both directions use the same socket. A line that isn't a valid message (bad JSON, not UTF-8, a known type with a missing or wrong field) is reported to the user and agent and dropped; the connection stays open.

### 2.1 Handshake

The app sends `hello` first:

```json
{"t":"hello","v":1,"token":"<PIPEUI_VIEW_TOKEN>","name":"my-sketch","formats":["bgra8","rgba8"],"profiles":["iosurface"]}
```

- `v` is the protocol major version (1).
- `formats` lists the pixel formats the app can write, in order of preference.
- `profiles` lists the optional GPU profiles it can use (§4). It may be `[]`.

The host answers with `welcome`, or with `refuse` and then closes the connection:

```json
{"t":"welcome","v":1,"profile":"file","format":"bgra8","width":1280,"height":720,"scale":2,"stride":5120,"slots":3,"file":"/var/folders/…/T/pw-k3x9/frames","slot_bytes":3686400,"generation":1}
{"t":"refuse","code":"bad_token","message":"…"}
```

`profile` is `file` (the core) or one of the profiles the app offered. Use the size in `welcome`, not `PIPEUI_VIEW_SIZE`: the view may have been resized before the app connected. `file` is present for the `file` profile only; a GPU profile adds its own fields instead (§4).

Refusal codes are `bad_token`, `version`, `busy` (another connection is live), `limits`, `bad_hello` and `host` (the host couldn't set the view up; not the app's fault). The first line must be `hello`: anything else is refused with `bad_hello`. The host refuses connections that send no `hello` within 2 s.

Right after `welcome` the host may restate the view's state: the current value of each value port (§2.4), `{"t":"focus","focused":true}` if the view has focus, and `{"t":"visible","visible":false}` if it is hidden.

### 2.2 The core frame path: a shared file

- `file` is a path the host created, sized to exactly `slots × slot_bytes`. Slot `i` starts at byte offset `i × slot_bytes`.
- **Map the file read-write** (`mmap` with `MAP_SHARED`, `MapViewOfFile`, `mmap.mmap` in Python, `MemoryMappedFile` in C#). Writing through ordinary file I/O at those offsets also works.
- **Pixel layout:** rows top to bottom, `stride` bytes per row (≥ `width × 4`), 4 bytes per pixel in `format`:
  - `bgra8` is B, G, R, A.
  - `rgba8` is R, G, B, A.
  - Colours are sRGB and alpha is straight. Set alpha to 255 for an opaque app.
- **Ownership:** at the start the app owns every slot. To show a frame:
  1. Write pixels into a slot you own.
  2. Send `{"t":"frame","slot":0,"seq":1,"generation":1}`. The slot is now the host's.
  3. Wait for `{"t":"release","slot":0}` before writing that slot again.

  `seq` starts at 1 on each connection and increases by one per frame. A frame may carry `"damage":[[x,y,w,h],…]` (at most 32 rects) to say only those pixels changed. Without it the whole frame changed. Each rect must be non-empty and inside the frame (`x + w ≤ width`, `y + h ≤ height`).
- **The first frame after `welcome` or `resize` must be complete:** the host copies all of it and ignores its damage.
- A frame for a slot that doesn't exist or isn't yours, with the wrong `seq`, or with bad damage, is reported and dropped. If the slot was yours, the host releases it straight back.
- **Pacing:** the host sends `release` once it has copied the frame, which can be before it is on screen. After the frame is drawn it sends `{"t":"shown","seq":1}`. The simplest correct loop renders one frame per `shown`. Never render faster than the host releases slots. When the panel caps the frame rate, `shown` is held back until the cap's gap has passed, so a loop that renders on `shown` keeps to it. The host always shows the newest frame and drops older ones unshown, so an older `seq` may never get its `shown`.
- **Resize:**
  1. The host sends `{"t":"resize","width":1600,"height":900,"scale":2,"stride":6400,"slot_bytes":5760000,"file":"…/frames-2","generation":2}`.
  2. Stop using the old file, map the new one, and from then on tag frames with the new `generation`. All slots of the new generation start as the app's.
  3. The host ignores frames tagged with an old generation, since a few can be in flight when `resize` lands. More of them than there are slots is reported as an error.

### 2.3 Input (host to app)

Coordinates are in **frame pixels**: (0,0) is the top-left of the frame and `width,height` its bottom-right. The host has already undone any letterboxing and scaling. `mods` is a list drawn from `shift`, `ctrl`, `alt` and `meta`.

```json
{"t":"pointer","kind":"move","x":412.5,"y":88,"buttons":["left"],"mods":[]}
{"t":"pointer","kind":"down","button":"left","x":412.5,"y":88,"mods":["shift"]}
{"t":"wheel","dx":0,"dy":-3,"unit":"lines","x":412.5,"y":88,"mods":[]}
{"t":"key","kind":"down","code":"KeyW","repeat":false,"mods":[]}
{"t":"text","text":"é"}
{"t":"focus","focused":true}
{"t":"visible","visible":false}
```

- Pointer `kind` is one of `move`, `down`, `up`, `enter`, `leave` and `cancel`. `button` is `left`, `right`, `middle`, `back` or `forward`.
- `code` is a [W3C UI Events `code`](https://www.w3.org/TR/uievents-code/) value, such as `KeyW`, `ArrowLeft`, `Space` or `Escape`.
- Moves are coalesced to at most one per host frame.
- Keys and text arrive only while the view has focus.
- When the view is hidden the host may stop sending `release` and `shown` until it is visible again, so the app should block or idle rather than spin. Frames sent while hidden are held, and copied in order once the view is shown. The host sends `visible` only when the panel asks it to pause the app; otherwise it just withholds `release` and `shown`.

### 2.4 Data ports (both ways)

The panel declares the app's data ports on its command (`ports.in`, `ports.out`).

- **How a value travels** depends on its mime. `application/json` and any `…+json` carry a JSON value in `data` (`null` included). `text/…` carries a string in `data`. Any other mime carries the bytes as standard base64 in `"base64"`, with no `data`.
- **In:** the host sends `{"t":"port","name":"level","mime":"application/json","data":<JSON value>}`. Value ports are sent again after every `welcome`; event ports are sent once, only while connected.
- **Out:** the app sends `{"t":"emit","name":"selection","mime":"application/json","data":{…}}`. Only declared out ports are accepted, and `mime` must be the port's declared mime exactly. The data is at most 1 MiB (for base64, the decoded bytes). Emits are coalesced to at most 100 per second per port: at most one every 10 ms, and when several arrive within that gap the latest wins.

### 2.5 Other messages

- **App to host:**
  - `{"t":"title","text":"Level 3"}`
  - `{"t":"cursor","shape":"default|pointer|text|crosshair|grab|grabbing|move|none"}`
  - `{"t":"log","level":"info|warn|error","text":"…"}`
  - `{"t":"bye"}`
- **Host to app:** `{"t":"bye","reason":"closed|restart|limits"}`. After it, exit or wait for the next connection.

### 2.6 A full exchange, core profile

```mermaid
sequenceDiagram
  participant H as "PolyWright host"
  participant A as "App client"
  H->>A: "spawn with PIPEUI_VIEW, PIPEUI_VIEW_TOKEN, PIPEUI_VIEW_SIZE"
  A->>H: "hello with token, formats, profiles"
  H-->>A: "welcome with profile file, size, slots, file path"
  A->>A: "map the file, draw into slot 0"
  A->>H: "frame slot 0, seq 1"
  H-->>A: "release slot 0"
  H-->>A: "shown seq 1"
  H-->>A: "pointer, key, text, port values"
  A->>H: "emit selection"
  H-->>A: "resize with new file, generation 2"
  H-->>A: "bye"
```

## 3. Rules and limits

- One connection per launch. If the connection drops while the app still runs, the app may reconnect and send `hello` again.
- Limits:
  - frames up to 8192 × 8192;
  - at most 2,000 messages a second from the app;
  - lines up to 64 KiB, except a `port` or `emit` message, which may carry up to 1 MiB of data (about 1.33 MiB as base64) plus 64 KiB of envelope;
  - every line counts towards the message rate, including ones the host drops.

  Breaking one gets `bye` with reason `limits` and an error the user and agent can see.
- The host never trusts the app: it validates every field, and a bad message is reported, never fatal to PolyWright.
- No network. The socket is local and private to the user.

## 4. Optional GPU profiles

Offer a profile in `hello` only if you implement it. **The host creates every GPU surface and hands it to the app; the app never creates one.** If the host can't use the profile, `welcome` picks `file`. If a GPU frame later fails on the host, the host sends `resize` with `"profile":"file"` and a new `generation`, and the app continues on the core path.

Everything in §2.2 still holds: slot ownership, `frame`, `release`, `shown`, `seq`, damage and generations. In every profile a slot is `width × height` pixels of **BGRA8** (bytes B, G, R, A; sRGB; straight alpha), whatever `formats` said. `welcome` and `resize` still carry `stride` and `slot_bytes`; ignore them and use the profile's own fields. A `resize` that keeps the profile carries no `profile` field, and all its fields come again for the new generation. **Send `frame` only once your writes to that slot have finished:** after the GPU work completed (`waitUntilCompleted`, a fence wait, `glFinish`), or for CPU writes after the unlock or sync step.

| Profile | Platform | `welcome` and `resize` carry | Host |
|---|---|---|---|
| `iosurface` | macOS | `"mach"`: a bootstrap service name (§4.1) | On. |
| `dmabuf` | Linux | `"fourcc"`, `"modifier"`, `"strides"`, `"offsets"`, and one fd per slot with the line (§4.2) | On where the host's Vulkan driver can export DMA-BUFs; `file` otherwise. |
| `dxgi` | Windows | `"names"`: one shared texture name per slot (§4.3) | **Off.** Untested on real Windows, so a host offers it only once a setting turns it on. |

### 4.1 `iosurface` (macOS)

The host creates `slots` IOSurfaces per generation (`'BGRA'`, 4 bytes per element, `width × height`) and checks in a Mach service under a random bootstrap name, the same for the whole session. `welcome` and each `resize` carry it as `"mach":"dev.polywright.view.…"`. There are no deprecated APIs here: no global IOSurfaces and no `bootstrap_register`.

The host answers only the process it launched and that process's descendants, by the pid in the request's audit trailer.

1. `bootstrap_look_up(bootstrap_port, welcome.mach, &service)`, once per `welcome` or `resize`.
2. Allocate a reply port: `mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &reply)`.
3. Send the request and wait for the reply in one `mach_msg` with `MACH_SEND_MSG | MACH_RCV_MSG | MACH_RCV_TIMEOUT`, 5000 ms.
   - The request header: `msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MAKE_SEND_ONCE)`, `msgh_size = 28`, `msgh_remote_port = service`, `msgh_local_port = reply`, `msgh_id = 0x70770001`.
   - Its body is `{uint32 generation}`, from the `welcome` or `resize`.
4. The reply is a complex message with `msgh_id = 0x70770002`: `mach_msg_body_t` with `descriptor_count` (`slots`, or 0), then that many `mach_msg_port_descriptor_t` in slot order, each moving a send right, then `{uint32 generation, uint32 status}` right after the last descriptor.
   - `status` 0 is OK.
   - `status` 1 means the generation isn't current, and there are no descriptors: re-read the socket, because a newer `resize` has arrived or is on its way.
   - A message with any other `msgh_id` (a send-once notification) means the host refused you: only the launched process and its descendants are answered.
5. For each port, `IOSurfaceLookupFromMachPort(port)`, then `mach_port_deallocate(mach_task_self(), port)`. Keep the `IOSurfaceRef`s until the next generation, then `CFRelease` them.
6. Render into slot `i`:
   - **Metal:** `newTextureWithDescriptor:iosurface:plane:0` with `MTLPixelFormatBGRA8Unorm`, `width × height`, usage `MTLTextureUsageRenderTarget`, then commit and `waitUntilCompleted` before `frame`.
   - **OpenGL:** `CGLTexImageIOSurface2D` onto a `GL_TEXTURE_RECTANGLE`, then `glFinish` before `frame`.
   - **CPU:** `IOSurfaceLock(s, 0, NULL)`, write rows of `IOSurfaceGetBytesPerRow(s)` bytes from `IOSurfaceGetBaseAddress(s)`, then `IOSurfaceUnlock(s, 0, NULL)` before `frame`.

Steps 1 to 5 in C (build Objective-C apps with `xcrun clang`; Homebrew's clang breaks linking):

```c
#include <IOSurface/IOSurface.h>
#include <mach/mach.h>
#include <servers/bootstrap.h>

/* Fetch generation `gen`'s surfaces from `name` into out[0..*count). 0 on success. */
int pipeui_fetch(const char *name, uint32_t gen, IOSurfaceRef out[3], uint32_t *count) {
  mach_port_t service, reply;
  if (bootstrap_look_up(bootstrap_port, name, &service) != KERN_SUCCESS) return -1;
  mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &reply);
  union { struct { mach_msg_header_t h; uint32_t gen; } req; uint32_t w[64]; } m = {0};
  m.req.h.msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MAKE_SEND_ONCE);
  m.req.h.msgh_size = sizeof m.req; /* 28 */
  m.req.h.msgh_remote_port = service;
  m.req.h.msgh_local_port = reply;
  m.req.h.msgh_id = 0x70770001;
  m.req.gen = gen;
  kern_return_t kr = mach_msg(&m.req.h, MACH_SEND_MSG | MACH_RCV_MSG | MACH_RCV_TIMEOUT,
                              sizeof m.req, sizeof m, reply, 5000, MACH_PORT_NULL);
  mach_port_deallocate(mach_task_self(), service);
  mach_port_mod_refs(mach_task_self(), reply, MACH_PORT_RIGHT_RECEIVE, -1);
  if (kr != MACH_MSG_SUCCESS || m.req.h.msgh_id != 0x70770002) return -1; /* refused */
  uint32_t n = m.w[6] > 3 ? 3 : m.w[6];         /* mach_msg_body_t */
  mach_msg_port_descriptor_t *d = (mach_msg_port_descriptor_t *)&m.w[7];
  uint32_t status = m.w[7 + 3 * n + 1];          /* after {generation} */
  for (uint32_t i = 0; i < n; i++) {
    if (status == 0) out[i] = IOSurfaceLookupFromMachPort(d[i].name);
    mach_port_deallocate(mach_task_self(), d[i].name);
  }
  *count = n;
  return (int)status; /* 1: stale generation, read the socket */
}
```

### 4.2 `dmabuf` (Linux)

The host's Vulkan device allocates `slots` linear `B8G8R8A8_UNORM` images per generation, with dedicated memory exported as DMA-BUFs. **The fds travel over the socket with `SCM_RIGHTS`, attached to the first byte of the `welcome` or `resize` line that announces them**, one per slot in slot order. The line carries:

- `"fourcc": 875713089`: `DRM_FORMAT_ARGB8888` (`'AR24'`), bytes B, G, R, A.
- `"modifier": 0`: `DRM_FORMAT_MOD_LINEAR`.
- `"strides": [s0, s1, …]`: bytes per row, per slot.
- `"offsets": [o0, o1, …]`: where each slot's pixels start in its buffer.

1. **Read the socket with `recvmsg`, always with room for fds, and queue every fd you receive, in order.** Plain `read` or `recv` silently drops them. In C:

   ```c
   char data[65536];
   union { struct cmsghdr h; char buf[CMSG_SPACE(8 * sizeof(int))]; } ctl;
   struct iovec iov = { data, sizeof data };
   struct msghdr msg = { .msg_iov = &iov, .msg_iovlen = 1,
                         .msg_control = ctl.buf, .msg_controllen = sizeof ctl.buf };
   ssize_t n = recvmsg(sock, &msg, MSG_CMSG_CLOEXEC);
   for (struct cmsghdr *c = CMSG_FIRSTHDR(&msg); c; c = CMSG_NXTHDR(&msg, c))
     if (c->cmsg_level == SOL_SOCKET && c->cmsg_type == SCM_RIGHTS)
       queue_push(fds, (int *)CMSG_DATA(c), (c->cmsg_len - CMSG_LEN(0)) / sizeof(int));
   /* then add data[0..n) to the line buffer as usual */
   ```

2. On a `welcome` or `resize` for `dmabuf`, take `slots` fds from the front of the queue. They arrive no later than the line's first byte, so they are queued by the time you parse it. Close the previous generation's fds.
3. Import slot `i` (`fd`, `strides[i]`, `offsets[i]`, `width × height`):
   - **Vulkan** (`VK_KHR_external_memory_fd`, `VK_EXT_external_memory_dma_buf`, `VK_EXT_image_drm_format_modifier`): create a `VK_FORMAT_B8G8R8A8_UNORM` image with `VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT`, chaining `VkExternalMemoryImageCreateInfo{ .handleTypes = VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT }` and `VkImageDrmFormatModifierExplicitCreateInfoEXT{ .drmFormatModifier = modifier, .drmFormatModifierPlaneCount = 1, .pPlaneLayouts = &(VkSubresourceLayout){ .offset = offsets[i], .rowPitch = strides[i] } }`. Allocate its memory with `VkImportMemoryFdInfoKHR{ .handleType = VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT, .fd = dup(fd) }` (Vulkan owns that fd once the allocation succeeds) and `VkMemoryDedicatedAllocateInfo`, with a memory type from `vkGetMemoryFdPropertiesKHR` and the image's requirements, then `vkBindImageMemory`. Render, wait on the fence, then send `frame`.
   - **EGL** (`EGL_EXT_image_dma_buf_import`): `eglCreateImageKHR(dpy, EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT, NULL, attrs)` with `EGL_WIDTH`, `EGL_HEIGHT`, `EGL_LINUX_DRM_FOURCC_EXT = fourcc`, `EGL_DMA_BUF_PLANE0_FD_EXT = fd`, `EGL_DMA_BUF_PLANE0_OFFSET_EXT = offsets[i]`, `EGL_DMA_BUF_PLANE0_PITCH_EXT = strides[i]`, `EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT = 0` and `EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT = 0`; bind it to a texture with `glEGLImageTargetTexture2DOES`, render into it through a framebuffer, then `glFinish` before `frame`.
   - **CPU:** `p = mmap(NULL, offsets[i] + strides[i] * height, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0)`. Around each write, `ioctl(fd, DMA_BUF_IOCTL_SYNC, &(struct dma_buf_sync){ DMA_BUF_SYNC_START | DMA_BUF_SYNC_WRITE })` and the same with `DMA_BUF_SYNC_END | DMA_BUF_SYNC_WRITE`. Row `y` starts at `p + offsets[i] + y * strides[i]`.

### 4.3 `dxgi` (Windows)

*Untested on real Windows: compile-checked and tested through fakes. A host leaves it out of its profiles until a setting turns it on.*

The host creates `slots` D3D11 textures per generation: `DXGI_FORMAT_B8G8R8A8_UNORM`, `width × height`, bound as render target and shader resource, with `D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX`. It names each with `IDXGIResource1::CreateSharedHandle` under a random name, and `welcome` and `resize` carry them as `"names":["pipeui-…-0", "pipeui-…-1", …]` in slot order. At the start each keyed mutex is released with key 0: the app's.

1. Create a D3D11 device (`D3D11CreateDevice`, `D3D11_CREATE_DEVICE_BGRA_SUPPORT`) and query `ID3D11Device1`.
2. For each name: `device1->OpenSharedResourceByName(name, DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE, IID_PPV_ARGS(&texture))`, then query the texture's `IDXGIKeyedMutex`.
3. To draw slot `i`: `mutex->AcquireSync(0, INFINITE)`, render into the texture (or `UpdateSubresource` it), `mutex->ReleaseSync(1)`, then send `frame`. The host acquires key 1, copies the slot, releases key 0, then sends `release`.
4. On the next generation, release the old textures and open the new names.

## 5. Checking a client

`polywright surface-test [--size 800x600] [--frames 120] [--profile file] -- <argv>` runs `<argv>` under a test host.

- It checks the handshake, slot ownership, generations, a resize, a hide and show cycle, scripted input (with `--echo`, input emitted back on an `echo` out port is checked), and the limits.
- `--profile` is `file` (the default) or this platform's GPU profile: `iosurface`, `dmabuf` or `dxgi`. With a GPU profile the test host offers it, fails the handshake unless the app is welcomed on it, and reads the last frame back from the GPU. Pass `file` first: every client needs it, and a GPU profile only adds to it.
- It prints a pass or fail report with the first problem and how to fix it, and saves the last frame as a PNG.
- It exits 0 only when everything passes.
