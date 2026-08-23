using Eidosc.CodeGen;
using Eidosc.Diagnostic;
using Eidosc.Pipeline;
using Eidosc.Tests.Fixtures;
using Xunit;

namespace Eidosc.Tests.Integration;

/// <summary>
/// 捕获子句 §4.2 门：fn ref(x) 借用捕获 + 内建 borrow effect。
/// 捕获经 Ref[T] 参数化物化（载荷持有借用句柄，创建期借用、调用期读取），
/// 闭包类型携带 borrow 标签：行多态组合子可接收（E := borrow 感染传播），
/// 逃逸进封闭行（返回类型/闭签名参数）在 UnifyEffectRow 处拒绝。
/// 对非 Clone 类型可用（own 需 Traits.Clone，ref 不需要）。
/// 已知边界（v1）：闭包载荷借用的活跃性未接入 BorrowChecker——借用存活期间
/// 移动被捕获值是未定义行为（类型层逃逸拒绝已防住主要风险），详见提案 §4.2。
/// </summary>
public partial class LlvmPipelineIntegrationTests
{
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureRefBorrow_WorksForNonCloneType()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        // Opaque 未派生 Clone：own 会 E2001，ref 借用捕获照常工作。
        const string source = """
Opaque :: type { tag :: Int }

main :: Unit -> Int
{
    _ => {
        v := Opaque { tag: 41 };
        g := fn ref(v) (_) => v.tag + 1;
        g(()) + v.tag
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_ref_nonclone");

        Assert.Equal(83, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureRefBorrow_EffectRowCombinatorPropagates()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
call_with_e[E: effects] :: (Unit -> Int need E) -> Int need E
{
    f => f(())
}

main :: Unit -> Int
{
    _ => {
        x := 5;
        g := fn ref(x) (_) => x;
        call_with_e(g) + x
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_ref_effect_row");

        // E := {borrow} 实例化：组合子内部调用借用闭包（5），外层 x 可用（5）。
        Assert.Equal(10, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureRefBorrow_MapCombinatorAcceptsBorrowClosure()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
import std.Seq

main :: Unit -> Int
{
    _ => {
        scale := 10;
        xs := [1, 2, 3];
        ys := map(xs)(fn ref(scale) (v) => v * scale);
        ys[0] + ys[1] + ys[2] + scale
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_ref_map_combinator");

        // Seq.map 的 (T -> U need E) 行参承接 borrow 闭包：[10,20,30] + 10。
        Assert.Equal(70, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureRefBorrow_EscapeToClosedReturnRowDenied()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
make :: Unit -> (Unit -> Int)
{
    _ => {
        x := 5;
        fn ref(x) (_) => x
    }
}

main :: Unit -> Int
{
    _ => make()(())
}
""";

        var failure = Assert.ThrowsAny<Xunit.Sdk.XunitException>(() => CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_ref_escape_return"));
        Assert.Contains("borrow", failure.Message, StringComparison.Ordinal);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureRefBorrow_EscapeViaClosedParamRowDenied()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
apply :: (Unit -> Int) -> Int
{
    f => f(())
}

main :: Unit -> Int
{
    _ => {
        x := 5;
        g := fn ref(x) (_) => x;
        apply(g)
    }
}
""";

        var failure = Assert.ThrowsAny<Xunit.Sdk.XunitException>(() => CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_ref_escape_param"));
        Assert.Contains("borrow", failure.Message, StringComparison.Ordinal);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureRefBorrow_MixedWithOwnClauses()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        // own(a) ref(b)：a 克隆捕获（Seq 有 Clone），b 借用捕获（Opaque 无 Clone 亦可）。
        const string source = """
Opaque :: type { tag :: Int }

main :: Unit -> Int
{
    _ => {
        a := [7];
        b := Opaque { tag: 40 };
        g := fn own(a) ref(b) (_) => len(ref a) + b.tag;
        g(()) + len(ref a) + b.tag
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_ref_mixed_own");

        Assert.Equal(82, execution.ExitCode);
    }
}
