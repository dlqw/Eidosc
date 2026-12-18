# Eidos 调用 Win32 和 Direct3D 11

这个示例会在 Windows x64 上创建一个 800 × 520 的交换链。我们会使用带有 Clang 和 `lld-link` 的 LLVM 工具链以及 Windows SDK。[启动脚本](run.ps1)会在源码仓库中通过 Cargo 构建编译器。如果你使用了独立示例包，脚本将会从 `PATH` 查找 `eidosc`，也可以通过 `-Compiler` 指定编译器的完整路径。

```powershell
.\run.ps1
```

[主程序](main.eidos)会调用 `Triangle.run`，并且会通过 `Result` 接收绘制结果。`Triangle` 模块已经将 Win32 声明和原生句柄保留在模块内部。它会调用 [CreateWindowExW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createwindowexw) 创建窗口，再调用 [D3D11CreateDeviceAndSwapChain](https://learn.microsoft.com/windows/win32/api/d3d11/nf-d3d11-d3d11createdeviceandswapchain) 创建设备和交换链。默认情况下，程序会先尝试硬件设备。如果创建失败，它会再尝试 WARP。

脚本会使用 `--freestanding` 生成目标文件，然后会通过 `/nodefaultlib` 和 `/entry:ed_start` 直接链接 Windows SDK 的导入库。构建过程已经移除了 C 源码编译步骤。程序会通过 `@repr(C)` 声明结构体的布局，通过 `@byRef` 传递临时副本的地址，并且会通过 `@vtable` 调用 COM 方法。Direct3D 11 会绘制三角形，DXGI 则会通过 [Present](https://learn.microsoft.com/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-present) 显示画面。

这个模块会在单个线程上使用一组静态存储，因此调用方不能并发执行 `Triangle.run`。绘制结束或初始化失败后，模块会清除设备上下文的绑定，并且会依次释放已经取得的接口。如果设备的最终引用计数仍然大于零，程序将会返回错误码 `-2`。

## 读取画面

```powershell
.\run.ps1 -Capture
```

这条命令会使用 WARP 并且会隐藏窗口。程序会在第一次显示之前映射纹理，通过 `Memory.withView` 读取像素，再将结果写入当前目录下的 `triangle.ppm`。如果文件已经存在，脚本和程序都会拒绝覆盖它。你可以修改 `vertices` 中的坐标和颜色，然后在另一个目录中生成新的截图。`-OutputDirectory` 只会改变目标文件和可执行文件的存放位置。
