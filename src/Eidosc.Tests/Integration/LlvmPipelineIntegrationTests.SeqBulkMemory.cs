using Eidosc.CodeGen;
using Eidosc.Diagnostic;
using Eidosc.Pipeline;
using Eidosc.Tests.Fixtures;
using Xunit;

namespace Eidosc.Tests.Integration;

/// <summary>
/// dense-memory 计划 Phase 3：Seq/SeqBuilder 批量内存原语
/// （copy_into/copy_range/fill/resize）经完整 LLVM 后端的行为门。
/// resize 等价 realloc：扩容补 fill 克隆、收缩真实截断。
/// </summary>
public partial class LlvmPipelineIntegrationTests
{
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void StdSeqBulkPrimitives_FillCopyRangeCopyInto()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
import std.Seq
import std.SeqBuilder

main :: Unit -> Int
{
    _ => {
        mut buf := SeqBuilder.freeze(SeqBuilder.push_seq(SeqBuilder.push(SeqBuilder.empty[Int](()))(1))([2, 3, 4, 5]));
        Seq.fill[Int](mref buf)(1)(1)(9);
        tail := Seq.copy_range[Int](ref buf)(2)(2);
        Seq.copy_into[Int](mref buf)(0)(ref tail)(0)(2);
        buf[0] * 1000 + buf[1] * 100 + buf[2] * 10 + buf[3]
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "std_seq_bulk_fill_copy");

        // [1,2,3,4,5] --fill(1,1,9)--> [1,9,3,4,5]
        //                --copy_range(2,2)--> tail=[3,4]
        //                --copy_into(0,tail,0,2)--> [3,4,3,4,5]
        Assert.Equal(3434, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void StdSeqBuilderResize_GrowAndShrinkLikeRealloc()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
import std.Seq
import std.SeqBuilder

main :: Unit -> Int
{
    _ => {
        mut builder := SeqBuilder.push_seq(SeqBuilder.push(SeqBuilder.empty[Int](()))(4))([5, 4, 5]);
        builder := SeqBuilder.resize[Int](builder)(5)(7);
        builder := SeqBuilder.resize[Int](builder)(4)(7);
        builder := SeqBuilder.resize[Int](builder)(4)(7);
        frozen := SeqBuilder.freeze(builder);
        frozen[0] * 1000 + frozen[1] * 100 + frozen[2] * 10 + frozen[3] +
            (Seq.len(ref frozen) - 4) * 100000
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "std_seq_builder_resize_realloc");

        // [4,5,4,5] --grow(5,7)--> [4,5,4,5,7] --shrink(4)--> [4,5,4,5]；no-op 保持。
        Assert.Equal(4545, execution.ExitCode);
    }

    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void StdSeqFill_OverwritesRangeOnly()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string source = """
import std.Seq
import std.SeqBuilder

main :: Unit -> Int
{
    _ => {
        mut xs := SeqBuilder.freeze(SeqBuilder.push_seq(SeqBuilder.empty[Int](()))([1, 2, 3, 4, 5, 6]));
        Seq.fill[Int](mref xs)(2)(3)(0);
        xs[0] * 100000 + xs[1] * 10000 + xs[2] * 1000 + xs[3] * 100 + xs[4] * 10 + xs[5]
    }
}
""";

        var execution = CompileAndRunSourceAtNativeWithContext(
            source,
            StdlibListImportInputFile(),
            "std_seq_fill_range_only");

        // 仅 [2..5) 被清零：[1,2,0,0,0,6]。
        Assert.Equal(120006, execution.ExitCode);
    }
}
