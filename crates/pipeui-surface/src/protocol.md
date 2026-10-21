# pipeui app view protocol, v1

This spec is for **agents writing a client inside a user's app**, in any language. The client lets the app render live into a PolyWright panel (`app_view` element) and receive the user's input. PolyWright ships no client library: write the client from this page, then check it with `polywright surface-test -- <argv>`.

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
{"t":"hello","v":1,"token":"<PIPEUI_VIEW_TOKEN>","name":"my-game","formats":["bgra8","rgba8"],"profiles":["iosurface"]}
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
- **Pacing:** the host sends `release` once it has copied the frame, which can be before it is on screen. After the frame is drawn it sends `{"t":"shown","seq":1}`. The simplest correct loop renders one frame per `shown`. Never render faster than the host releases slots. The host always shows the newest frame and drops older ones unshown, so an older `seq` may never get its `shown`.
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

Offer a profile in `hello` only if you implement it. If the host can't use it, `welcome` picks `file`. If a GPU frame later fails to import, the host sends `resize` with `"profile":"file"` and a new `generation`, and the app continues on the core path.

| Profile | Platform | What the app does |
|---|---|---|
| `iosurface` | macOS | **The host creates the IOSurfaces** (BGRA8, `width × height`, `slots` of them). `welcome` (and each `resize`) carries `"mach":"<service name>"`. The app fetches them over Mach, as described below, then renders into each with Metal (`newTextureWithDescriptor:iosurface:plane:0`) or OpenGL (`CGLTexImageIOSurface2D`). The `frame` message is unchanged. Send it only after the GPU work that wrote the slot has completed (`waitUntilCompleted`), or, for CPU writes, after `IOSurfaceUnlock`. |
| `dxgi` | Windows | **The host creates the textures** (D3D11, BGRA8, shared NT handle + keyed mutex) and names them. `welcome` (and each `resize`) carries `"names":["…", …]`, one per slot. The app opens each with `ID3D11Device1::OpenSharedResourceByName(name, DXGI_SHARED_RESOURCE_READ \| DXGI_SHARED_RESOURCE_WRITE, …)`, acquires its keyed mutex with key 0, renders, releases with key 1, then sends `frame`. *(Phase 2: finalised and tested when the Windows host lands.)* |
| `dmabuf` | Linux | **The host allocates** single-plane DMA-BUFs and sends their fds over the socket with `SCM_RIGHTS` on the `welcome` (or `resize`) line, along with `"fourcc"`, `"modifier"`, `"strides"` and `"offsets"`. The app imports them into Vulkan (`VK_EXT_external_memory_dma_buf`) or EGL (`EGL_LINUX_DMA_BUF_EXT`). *(Phase 2: finalised and tested when the Linux host lands.)* |

### 4.1 Fetching the host's IOSurfaces (macOS)

There are no deprecated APIs here: no global IOSurfaces and no `bootstrap_register`.

1. `bootstrap_look_up(bootstrap_port, welcome.mach, &service)`, done once per `welcome` or `resize`.
2. Allocate a reply port: `mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &reply)`.
3. Send the request and wait for the reply in one call: `mach_msg(&msg.header, MACH_SEND_MSG | MACH_RCV_MSG, sizeof(request), sizeof(reply_buf), reply, 5000 /*ms*/ with MACH_RCV_TIMEOUT, MACH_PORT_NULL)`.
   - The request header: `msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MAKE_SEND_ONCE)`, `msgh_remote_port = service`, `msgh_local_port = reply`, `msgh_id = 0x70770001`.
   - Its body is `{uint32 generation}`.
4. The reply is a complex message (`msgh_id = 0x70770002`): `mach_msg_body_t` with `descriptor_count = slots`, then `slots` × `mach_msg_port_descriptor_t` (slot order), then `{uint32 generation, uint32 status}`. `status` is 0 for OK. Otherwise there are no descriptors: re-read the socket, because a newer `resize` may have arrived.
5. For each port, `IOSurfaceLookupFromMachPort(port)`, then `mach_port_deallocate(mach_task_self(), port)`. Keep the `IOSurfaceRef`s until the next generation, then `CFRelease` them.

The host answers only requests from the process it launched or one of its descendants, checked by the audit trailer's pid. Objective-C apps should be built with `xcrun clang`.

## 5. Checking a client

`polywright surface-test [--size 800x600] [--frames 120] -- <argv>` runs `<argv>` under a test host.

- It checks the handshake, slot ownership, generations, a resize, a hide and show cycle, scripted input (with `--echo`, input emitted back on an `echo` out port is checked), and the limits.
- It prints a pass or fail report with the first problem and how to fix it, and saves the last frame as a PNG.
- It exits 0 only when everything passes.
