# Eidos 调用 Win32 和 Direct3D 11

这个示例会在 Windows x64 上创建一个 800 × 520 的交换链。你需要安装 Clang 和 Windows SDK。如果你使用的是独立示例包，启动脚本会从 PATH 查找 eidosc。

```powershell
.\run.ps1
```

[主程序](main.eidos)通过 `extern "C"` 声明了 Win32 函数。它会调用 [CreateWindowExW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createwindowexw) 创建窗口，再调用 [D3D11CreateDeviceAndSwapChain](https://learn.microsoft.com/windows/win32/api/d3d11/nf-d3d11-d3d11createdeviceandswapchain) 创建设备和交换链。默认情况下，程序会先尝试硬件设备。如果创建失败，它会再尝试 WARP。

Eidos 负责顶点和颜色、消息循环、绘制顺序以及退出时的资源清理。[C 绑定](d3d11.c)为 Win32 结构体和 COM 指针提供了存储空间，编译了两个 HLSL 着色器，并且封装了 COM 方法。Direct3D 11 会绘制三角形，DXGI 则通过 [Present](https://learn.microsoft.com/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-present) 显示画面。代码中的 `u64` 地址只适用于 64 位 Windows。

## 读取画面

```powershell
.\run.ps1 -Capture
```

这条命令会使用 WARP，保留隐藏窗口，并在第一次显示之前把后台缓冲区读回当前目录下的 `triangle.ppm`。如果文件已经存在，脚本会停止。你可以修改 `vertices` 中的坐标和颜色，再到另一个目录查看变化。
