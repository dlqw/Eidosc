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

    /// <summary>
    /// 字段路径捕获（提案 §4 批量访问形态）：own(p.field) 捕获字段的克隆
    ///（外层记录保持完整可用）；own(p.{a, b}) 批量；move(p.field) 脱糖为常规
    /// 字段读取 let（RC 载荷字段为保留共享——与用户手写完全同语义）。
    /// </summary>
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureClause_FieldPathOwn_ClonesFieldKeepsOuterWhole()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
import std.Seq

Holder :: type { buf :: Seq[Int], tag :: Int }

main :: Unit -> Int
{
    _ => {
        h := Holder { buf: [4, 5], tag: 7 };
        g := fn own(h.buf) (n) => len(ref h.buf) + n;
        g(1) + len(ref h.buf) + h.tag
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_own_field_path");

        // 闭包持有字段克隆（len=2）；外层 h 整体可用（buf len=2、tag=7）。
        Assert.Equal(2 + 1 + 2 + 7, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureClause_FieldPathBulkOwn()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
Holder :: type { heavy :: Int, items :: Int, tag :: Int }

main :: Unit -> Int
{
    _ => {
        h := Holder { heavy: 41, items: 7, tag: 1 };
        g := fn own(h.{heavy, items}) (n) => h.heavy + h.items + n;
        g(1) + h.heavy + h.items + h.tag
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_own_field_bulk");

        // 两字段均克隆捕获（41+7+1），外层全字段可用（41+7+1）。
        Assert.Equal(98, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureClause_FieldPathMove_PartialMoveOut()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
import std.Seq

Holder :: type { buf :: Seq[Int], tag :: Int }

main :: Unit -> Int
{
    _ => {
        h := Holder { buf: [4, 5], tag: 3 };
        g := fn move(h.buf) (_) => len(ref h.buf) * 10;
        g(()) + h.tag
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_move_field_path");

        // 闭包取得字段值（len=2 → 20）；外层其余字段（tag=3）不受影响。
        Assert.Equal(23, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureClause_FieldPathMove_FollowsFieldValueSemantics()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        // move(p.field) 脱糖为 let cap = p.field——语义即语言的常规字段读取：
        // RC 载荷字段为保留共享（外层 h.buf 保持可用），不引入任何新语义。
        const string source = """
import std.Seq

Holder :: type { buf :: Seq[Int], tag :: Int }

main :: Unit -> Int
{
    _ => {
        h := Holder { buf: [4, 5], tag: 3 };
        g := fn move(h.buf) (_) => len(ref h.buf);
        g(()) + h.tag + len(ref h.buf)
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_move_field_value_semantics");

        Assert.Equal(2 + 3 + 2, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void CaptureClause_FieldPathNestedRecordCapture()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
Inner :: type { val :: Int }
Outer :: type { inner :: Inner, tag :: Int }

main :: Unit -> Int
{
    _ => {
        o := Outer { inner: Inner { val: 41 }, tag: 2 };
        g := fn own(o.inner.val) (n) => o.inner.val + n;
        g(1) + o.inner.val + o.tag
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "capture_own_field_nested");

        // 深路径 own(o.inner.val)：嵌套成员链重写为字段克隆（41+1），外层完整。
        Assert.Equal(85, execution.ExitCode);
    }
}
