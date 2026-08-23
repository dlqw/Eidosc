using Eidosc.Bindgen.Clang;
using Eidosc.Tests.Fixtures;
using Xunit;

namespace Eidosc.Tests.Integration;

/// <summary>
/// malloc 标量缓冲提升门（dense-memory 计划 Phase 2）：封闭生命周期
///（下标读/写/复合、free）的 T* buf = malloc(n * sizeof(T)) 提升为 Seq[T]
/// 承载；任一逃逸形态（传参、指针算术）回退 RawPtr 地板。与 clang 对拍一致。
/// </summary>
public partial class LlvmPipelineIntegrationTests
{
    /// <summary>
    /// 提升主路径：声明 RuntimeArray.with_capacity[T](n)、读经核心下标、
    /// 写（含复合赋值/自增）经 RuntimeArray.set(mref buf)、free 翻译期消除；
    /// unsigned char 像素缓冲同提升。全程不经 Ffi。
    /// </summary>
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void C2E_BufferPromotion_MallocToSeq_ParityWithClang()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string cSource = """
            #include <stdlib.h>

            int fill_and_sum(int n)
            {
                int* buf = malloc(n * sizeof(int));
                for (int i = 0; i < n; i++) {
                    buf[i] = i * i;
                }
                buf[3] += 10;
                buf[0]++;
                int total = 0;
                for (int i = 0; i < n; i++) {
                    total += buf[i];
                }
                free(buf);
                return total;
            }

            int pixel_mix(int w, int h)
            {
                unsigned char* px = malloc(w * h * 3 * sizeof(unsigned char));
                for (int i = 0; i < w * h * 3; i++) {
                    px[i] = (unsigned char)(i % 251);
                }
                int acc = 0;
                for (int i = 0; i < w * h * 3; i += 7) {
                    acc += px[i];
                }
                free(px);
                return acc % 199;
            }

            int compute(void)
            {
                int a = fill_and_sum(8);
                int b = pixel_mix(9, 5);
                return (a + b) % 251;
            }
            """;

        var referenceExit = RunCReference(cSource, "int compute(void);\nint main(void) { return compute(); }\n");

        var translated = TranslateC2E(cSource);
        // 声明提升：malloc → RuntimeArray.with_capacity[T](n)。
        Assert.Contains("mut buf := RuntimeArray.with_capacity[Int](n)", translated, StringComparison.Ordinal);
        Assert.Contains("mut px := RuntimeArray.with_capacity[Int](w * h * 3)", translated, StringComparison.Ordinal);
        // 写回：原地 set（容量界内），复合赋值/自增共用。
        Assert.Contains("RuntimeArray.set(mref buf)(i)(i * i)", translated, StringComparison.Ordinal);
        Assert.Contains("RuntimeArray.set(mref buf)(3)(buf[3] + (10))", translated, StringComparison.Ordinal);
        Assert.Contains("RuntimeArray.set(mref buf)(0)(buf[0] + 1)", translated, StringComparison.Ordinal);
        Assert.Contains("RuntimeArray.set(mref px)(i)((i % 251))", translated, StringComparison.Ordinal);
        // 读：核心下标（非消耗）。
        Assert.Contains("total := total + (buf[i])", translated, StringComparison.Ordinal);
        Assert.Contains("acc := acc + (px[i])", translated, StringComparison.Ordinal);
        // free 翻译期消除 + 按需 import；不再触 Ffi。
        Assert.DoesNotContain("Ffi.free", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("Ffi.malloc", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("import std.Ffi", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("need ffi", translated, StringComparison.Ordinal);
        Assert.Contains("import std.RuntimeArray", translated, StringComparison.Ordinal);

        var eidosSource = translated + """

            main :: Unit -> Int
            {
                _ => compute()
            }
            """;

        var execution = CompileAndRunSourceAtNative(
            eidosSource,
            "c2e_bufferpromo_native.eidos",
            "c2e_bufferpromo_native");

        Assert.Equal(referenceExit, execution.ExitCode);
        Assert.Equal(36, execution.ExitCode);
    }

    /// <summary>
    /// 逃逸降级：缓冲传参给 RawPtr 被调方、指针算术别名——白名单破坏即整体
    /// 回退 RawPtr 地板（Ffi.malloc / Ffi.free），行为与 clang 对拍一致。
    /// </summary>
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void C2E_BufferPromotion_EscapeStaysRawPtr_ParityWithClang()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string cSource = """
            #include <stdlib.h>

            int consume(int* p, int n)
            {
                int t = 0;
                for (int i = 0; i < n; i++) {
                    t += p[i];
                }
                return t;
            }

            int escaped_to_call(int n)
            {
                int* buf = malloc(n * sizeof(int));
                for (int i = 0; i < n; i++) {
                    buf[i] = i;
                }
                int r = consume(buf, n);
                free(buf);
                return r;
            }

            int arith_escape(int n)
            {
                int* buf = malloc(n * sizeof(int));
                for (int i = 0; i < n; i++) {
                    buf[i] = i + 1;
                }
                int* q = buf + 2;
                int v = q[1];
                free(buf);
                return v;
            }

            int compute(void)
            {
                return escaped_to_call(6) + arith_escape(6);
            }
            """;

        var referenceExit = RunCReference(cSource, "int compute(void);\nint main(void) { return compute(); }\n");

        var translated = TranslateC2E(cSource);
        // 逃逸即整体回退：不发射任何提升形态，保持 Ffi 地板。
        Assert.DoesNotContain("RuntimeArray.with_capacity", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("RuntimeArray.set", translated, StringComparison.Ordinal);
        Assert.Contains("Ffi.malloc", translated, StringComparison.Ordinal);
        Assert.Contains("Ffi.free", translated, StringComparison.Ordinal);

        var eidosSource = translated + """

            main :: Unit -> Int
            {
                _ => compute()
            }
            """;

        var execution = CompileAndRunSourceAtNative(
            eidosSource,
            "c2e_bufferescape_native.eidos",
            "c2e_bufferescape_native");

        Assert.Equal(referenceExit, execution.ExitCode);
        Assert.Equal(19, execution.ExitCode);
    }
}
