# Draw a triangle with Win32 and Direct3D 11

This Windows x64 example creates an 800 × 520 swap chain. Install LLVM with Clang and `lld-link`, plus the Windows SDK. From a source checkout, the script uses Cargo to build the compiler. With a standalone download, put `eidosc` on `PATH` or pass its absolute path to `-Compiler`. Run the script from this directory.

```powershell
.\run.ps1
```

[The Eidos entry point](main.eidos) calls `Triangle.run` and receives a `Result`. The module keeps native handles and Windows declarations private. It opens a window with [CreateWindowExW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createwindowexw), then calls [D3D11CreateDeviceAndSwapChain](https://learn.microsoft.com/windows/win32/api/d3d11/nf-d3d11-d3d11createdeviceandswapchain). If hardware device creation fails, the program retries with WARP.

The [script](run.ps1) emits one freestanding Eidos object and links the Windows SDK libraries with `/nodefaultlib` and `/entry:ed_start`. No C source or CRT startup is required. The module defines native records with `@repr(C)`, passes call-scoped copies using `@byRef`, and invokes COM methods through `@vtable`. Direct3D 11 draws the triangle. DXGI displays the back buffer with [Present](https://learn.microsoft.com/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-present).

Run one instance of `Triangle.run` at a time because the module uses static storage. Cleanup unbinds the context and releases acquired interfaces on success and failure. A nonzero final device reference count returns error code `-2`.

## Capture the back buffer

```powershell
.\run.ps1 -Capture
```

This mode uses WARP and keeps the window hidden. Before the first presentation the program reads mapped pixels with `Memory.withView` and writes `triangle.ppm` in the working directory. Both the script and the executable refuse to overwrite an existing file. Change the coordinates or colors in `vertices`, then use a fresh working directory to compare frames. The `-OutputDirectory` option controls only the object and executable paths.
