# Draw a triangle with Win32 and Direct3D 11

This Windows x64 example creates an 800 × 520 swap chain. Install Clang and the Windows SDK. From a source checkout, the script uses Cargo to build the compiler. With a standalone download, put `eidosc` on `PATH` or pass its absolute path to `-Compiler`. Run the script from this directory.

```powershell
.\run.ps1
```

[The Eidos entry point](main.eidos) declares Windows functions with `extern "C"`. It opens a window with [CreateWindowExW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createwindowexw), then calls [D3D11CreateDeviceAndSwapChain](https://learn.microsoft.com/windows/win32/api/d3d11/nf-d3d11-d3d11createdeviceandswapchain). If hardware device creation fails, the program retries with WARP.

Eidos sets vertex positions and colors, runs the message loop, issues the draw calls and initiates cleanup. The [C bindings](d3d11.c) store Win32 structures and COM pointers, compile two HLSL shaders and wrap the COM methods. Direct3D 11 draws the triangle. DXGI displays the back buffer with [Present](https://learn.microsoft.com/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-present). The `u64` pointer representation assumes a 64-bit Windows process.

## Capture the back buffer

```powershell
.\run.ps1 -Capture
```

This mode uses WARP and keeps the window hidden. Before the first presentation it reads the back buffer into `triangle.ppm` in the working directory. The script refuses to overwrite an existing file. Change the coordinates or colors in `vertices`, then use a fresh output directory to compare the frames.
