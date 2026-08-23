using Eidosc.CodeGen;
using Eidosc.Diagnostic;
using Eidosc.Pipeline;
using Eidosc.Tests.Fixtures;
using Xunit;

namespace Eidosc.Tests.Integration;

/// <summary>
/// 捕获子句（capture clauses as effects 提案 v1）门：fn own(x) 在闭包创建期
/// 捕获自有克隆（外层保留所有权、无 E1001），fn move(x) 显式声明默认移动捕获。
/// own 脱糖为块内影子 let（prelude TraitInvoke.clone_value 合成调用），语义与
/// 用户手写的克隆前置仪式完全一致——「Clone is never a fallback」不被违反。
/// </summary>
public partial class LlvmPipelineIntegrationTests
{
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureClause_OwnClonesAtCreationAndOuterStaysUsable()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
main :: Unit -> Int
{
    _ => {
        xs := [1, 2, 3];
        total := 100;
        g := fn own(xs) (n) => len(ref xs) + n;
        total + g(7) + len(ref xs)
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_own_creates_clone");

        // 闭包持有克隆（len=3）；外层 xs 捕获后继续可用（len=3，无 E1001）。
        Assert.Equal(113, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureClause_DefaultMoveCaptureStillTriggersE1001()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        // 对照组：不带 own 的按值捕获照旧移动（E1001）——own 是纯增强，不改默认。
        const string source = """
main :: Unit -> Int
{
    _ => {
        xs := [1, 2, 3];
        g := fn (n) => len(take(xs)(1)) + n;
        g(7) + len(ref xs)
    }
}
""";

        var failure = Assert.ThrowsAny<Xunit.Sdk.XunitException>(() => CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_default_move_e1001"));
        Assert.Contains("E1001", failure.Message, StringComparison.Ordinal);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureClause_MixedOwnAndMoveAndUnusedNames()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
main :: Unit -> Int
{
    _ => {
        xs := [1, 2, 3];
        ys := [4, 5];
        g := fn own(xs, not_captured) move(ys) (n) => len(ref xs) + len(ys) + n;
        len(ref xs) + g(1)
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_mixed_clauses");

        // own(xs)：克隆捕获，外层可用（3）；not_captured 未在闭包体出现，
        // 不生成克隆、无副作用（影子绑定为无害的未用 let）；move(ys)：移动捕获
        //（闭包内 len(ys)=2），外层 ys 不可再用。
        Assert.Equal(3 + (3 + 2 + 1), execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureClause_OwnOnNonCloneTypeReportsTraitDiagnostic()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        // 非 Clone 类型（Opaque 未派生 Clone）→ 合成 clone 调用的常规 trait 约束诊断。
        const string source = """
Opaque :: type { tag :: Int }

main :: Unit -> Int
{
    _ => {
        v := Opaque { tag: 1 };
        g := fn own(v) (_) => v.tag;
        g(())
    }
}
""";

        var failure = Assert.ThrowsAny<Xunit.Sdk.XunitException>(() => CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_own_requires_clone"));
        Assert.Contains("Clone", failure.Message, StringComparison.Ordinal);
    }
}
