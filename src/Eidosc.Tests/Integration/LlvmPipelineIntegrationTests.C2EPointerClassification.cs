using Eidosc.Bindgen.Clang;
using Eidosc.Tests.Fixtures;
using Xunit;

namespace Eidosc.Tests.Integration;

/// <summary>
/// 指针分类（dense-memory 计划 Phase 1）与移动语义（Phase 4）门：
/// const R* 只读不逃逸提升为 Ref[R] 借用；逃逸/写/NULL 回退 RawPtr 地板；
/// 结构体按值传参不插入 Clone。与 clang 对拍行为一致。
/// </summary>
public partial class LlvmPipelineIntegrationTests
{
    /// <summary>
    /// 指针分类（dense-memory Phase 1）：const R* 值记录参数只读不逃逸时提升为
    /// Ref[R] 借用——签名、成员读（(*p).m）、整对象读（*p）、转发、&amp;局部 调用点适配，
    /// 全程不经 accessor shim / Ffi。
    /// </summary>
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void C2E_PointerClassification_RefBorrow_ParityWithClang()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string cSource = """
            struct Point { int x; int y; };

            int get_x(const struct Point* p) { return p->x; }

            int sum_fields(const struct Point* p)
            {
                return p->x + p->y;
            }

            int paren_read(const struct Point* p) { return (*p).y; }

            int whole_read(const struct Point* p)
            {
                struct Point q = *p;
                return q.x + q.y;
            }

            int forward_sum(const struct Point* p) { return sum_fields(p); }

            int compute(void)
            {
                struct Point pt = { 3, 4 };
                return get_x(&pt) + sum_fields(&pt) + paren_read(&pt) +
                    whole_read(&pt) + forward_sum(&pt);
            }
            """;

        var referenceExit = RunCReference(cSource, "int compute(void);\nint main(void) { return compute(); }\n");

        var translated = TranslateC2E(cSource);
        // 签名提升：const Point* → Ref[Point]。
        Assert.Contains("get_x :: Ref[Point] -> Int", translated, StringComparison.Ordinal);
        Assert.Contains("sum_fields :: Ref[Point] -> Int", translated, StringComparison.Ordinal);
        Assert.Contains("paren_read :: Ref[Point] -> Int", translated, StringComparison.Ordinal);
        Assert.Contains("whole_read :: Ref[Point] -> Int", translated, StringComparison.Ordinal);
        Assert.Contains("forward_sum :: Ref[Point] -> Int", translated, StringComparison.Ordinal);
        // 成员读走值投影（(*p).m），不再经 accessor shim / Ffi。
        Assert.Contains("(*p).x", translated, StringComparison.Ordinal);
        Assert.Contains("(*p).y", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("c2e_Point_x_get", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("import std.Ffi", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("need ffi", translated, StringComparison.Ordinal);
        // 调用点适配：&pt → ref pt；转发参数原样传递。
        Assert.Contains("get_x(ref pt)", translated, StringComparison.Ordinal);
        Assert.Contains("sum_fields(p)", translated, StringComparison.Ordinal);

        var eidosSource = translated + """

            main :: Unit -> Int
            {
                _ => compute()
            }
            """;

        var execution = CompileAndRunSourceAtNative(
            eidosSource,
            "c2e_refborrow_native.eidos",
            "c2e_refborrow_native");

        Assert.Equal(referenceExit, execution.ExitCode);
        Assert.Equal(28, execution.ExitCode);
    }

    /// <summary>
    /// 指针分类降级：比较（p == 0）、成员取址（&amp;p-&gt;m）、非 const 写路径
    /// 一律回退 RawPtr 地板（Ffi / accessor shim），行为与 clang 对拍一致。
    /// </summary>
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void C2E_PointerClassification_Demotion_ParityWithClang()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string cSource = """
            struct Point { int x; int y; };

            int null_check(const struct Point* p) { return p == 0; }

            int writer(struct Point* p)
            {
                p->x = 5;
                return p->x;
            }

            int member_addr(const struct Point* p)
            {
                int* q = &p->x;
                *q = *q + 1;
                return *q;
            }

            int null_arg(const struct Point* p)
            {
                if (p == 0) { return 10; }
                return p->x;
            }

            // 函数体借用干净（只读成员）：单凭体内扫描会提升为 Ref[R]，
            // 但 NULL 调用点必须把它钉回 RawPtr（通用调用约束边）。
            int clean_read(const struct Point* p) { return p->y; }

            int compute(void)
            {
                struct Point pt;
                pt.x = 1;
                pt.y = 2;
                // NULL 调用点静态存在（约束分类降级），运行时永不执行（C 语义下解引用 NULL 未定义）。
                if (pt.x == 99) { return clean_read(0) + 100; }
                return null_check(&pt) + writer(&pt) + member_addr(&pt) +
                    null_arg(0) + clean_read(&pt);
            }
            """;

        var referenceExit = RunCReference(cSource, "int compute(void);\nint main(void) { return compute(); }\n");

        // shim 以绝对路径 include 原 input.c：保留输入目录直至原生编译完成。
        var inputDirectory = string.Empty;
        try
        {
            var translated = TranslateC2EKeepingInputFile(cSource, out var nativeShimSource, out inputDirectory);
            // 比较与取址逃逸 → RawPtr 地板；非 const 指针本就不在候选；
            // NULL 实参的调用点同样把被调方钉回 RawPtr（无 Option 借用前）。
            Assert.Contains("null_check :: RawPtr -> Int", translated, StringComparison.Ordinal);
            Assert.Contains("writer :: RawPtr -> Int", translated, StringComparison.Ordinal);
            Assert.Contains("member_addr :: RawPtr -> Int", translated, StringComparison.Ordinal);
            Assert.Contains("null_arg :: RawPtr -> Int", translated, StringComparison.Ordinal);
            Assert.Contains("clean_read :: RawPtr -> Int", translated, StringComparison.Ordinal);
            Assert.Contains("c2e_Point_x_set", translated, StringComparison.Ordinal);

            var eidosSource = translated + """

                main :: Unit -> Int
                {
                    _ => compute()
                }
                """;

            var execution = CompileAndRunSourceAtNative(
                eidosSource,
                "c2e_demote_native.eidos",
                "c2e_demote_native",
                nativeCSource: nativeShimSource);

            Assert.Equal(referenceExit, execution.ExitCode);
            Assert.Equal(23, execution.ExitCode);
        }
        finally
        {
            if (inputDirectory.Length > 0)
            {
                Directory.Delete(inputDirectory, true);
            }
        }
    }

    /// <summary>
    /// 移动语义（Phase 4）：结构体按值传参保持 Eidos 按值移动/拷贝（derive Copy），
    /// 翻译产物不插入 Clone。
    /// </summary>
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void C2E_StructByValue_NoCloneInserted_ParityWithClang()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string cSource = """
            struct Point { int x; int y; };

            int take(struct Point p) { return p.x * 10 + p.y; }

            int compute(void)
            {
                struct Point a = { 2, 3 };
                return take(a) + take(a);
            }
            """;

        var referenceExit = RunCReference(cSource, "int compute(void);\nint main(void) { return compute(); }\n");

        var translated = TranslateC2E(cSource);
        Assert.Contains("take :: Point -> Int", translated, StringComparison.Ordinal);
        Assert.Contains("@[derive(Copy)]", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("clone_value", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("Seq.clone", translated, StringComparison.Ordinal);

        var eidosSource = translated + """

            main :: Unit -> Int
            {
                _ => compute()
            }
            """;

        var execution = CompileAndRunSourceAtNative(
            eidosSource,
            "c2e_byvalue_native.eidos",
            "c2e_byvalue_native");

        Assert.Equal(referenceExit, execution.ExitCode);
        Assert.Equal(46, execution.ExitCode);
    }

    /// <summary>
    /// MRef 臂（dense-memory Phase 1 可写臂）：非 const R* 值记录参数在成员读写
    /// 不逃逸时提升为 MRef[R]——签名、成员写（(*p).m = v 经解引用位的字段写，
    /// E1103 使整对象重绑不可达）、&amp;局部 → mref 局部 适配，全程不经 Ffi。
    /// </summary>
    [Fact]
    [Trait(TestCategories.Category, TestCategories.Native)]
    public void C2E_PointerClassification_MRefWritableArm_ParityWithClang()
    {
        if (!ToolExists("clang"))
        {
            return;
        }

        const string cSource = """
            struct Point { int x; int y; };

            int bump_x(struct Point* p)
            {
                p->x = p->x + 1;
                return p->x;
            }

            int scale_both(struct Point* p, int k)
            {
                p->x = p->x * k;
                p->y = p->y * k;
                return p->x + p->y;
            }

            int forward_bump(struct Point* p) { return bump_x(p); }

            int compute(void)
            {
                struct Point pt = { 3, 4 };
                int a = bump_x(&pt);
                int b = scale_both(&pt, 10);
                int c = forward_bump(&pt);
                return a * 100000 + b * 10 + c;
            }
            """;

        var referenceExit = RunCReference(cSource, "int compute(void);\nint main(void) { return compute(); }\n");
        var translated = TranslateC2E(cSource);
        Assert.Contains("bump_x :: MRef[Point] -> Int", translated, StringComparison.Ordinal);
        Assert.Contains("scale_both :: MRef[Point] -> Int -> Int", translated, StringComparison.Ordinal);
        Assert.Contains("forward_bump :: MRef[Point] -> Int", translated, StringComparison.Ordinal);
        Assert.Contains("(*p).x = (*p).x + 1", translated, StringComparison.Ordinal);
        Assert.Contains("(*p).y = (*p).y * k", translated, StringComparison.Ordinal);
        Assert.Contains("bump_x(mref pt)", translated, StringComparison.Ordinal);
        Assert.Contains("scale_both(mref pt, 10)", translated, StringComparison.Ordinal);
        Assert.Contains("bump_x(p)", translated, StringComparison.Ordinal);
        Assert.DoesNotContain("import std.Ffi", translated, StringComparison.Ordinal);

        var eidosSource = translated + """

            main :: Unit -> Int
            {
                _ => compute()
            }
            """;

        var execution = CompileAndRunSourceAtNative(
            eidosSource,
            "c2e_mref_arm_native.eidos",
            "c2e_mref_arm_native");

        Assert.Equal(referenceExit, execution.ExitCode);
        // bump_x: (3+1)=4 → a=4；scale_both(10)：(4*10)+(4*10)=80 → b=80；
        // forward_bump: (40+1)=41 → c=41。4*100000 + 80*10 + 41 = 400841。
        Assert.Equal(400841, execution.ExitCode);
    }

    /// <summary>
    /// MRef 臂降级：整对象解引用写（*p = R{...}）不可经借用投影（E1103），
    /// 保持 RawPtr 地板。
    /// </summary>
    [Fact]
    public void C2E_PointerClassification_WholeObjectWriteStaysRawPtr()
    {
        Assert.True(ClangNative.TryLoad(out var loadError, out var api), loadError);
        var dir = Path.Combine(Path.GetTempPath(), $"c2e_mrefdemote_{Guid.NewGuid():N}");
        Directory.CreateDirectory(dir);
        try
        {
            var cPath = Path.Combine(dir, "input.c");
            File.WriteAllText(cPath, """
                struct Point { int x; int y; };
                int replace_all(struct Point* p, int v)
                {
                    *p = (struct Point){ v, v };
                    return p->x + p->y;
                }
                """);
            var result = new CBodyTranslator(api!).Translate(cPath);
            // 整对象解引用写不可经借用投影（E1103 通道外）——不得提升为 MRef
            //（复合字面量本身不受支持时函数留在跳过列表，同样不产生 MRef 签名）。
            Assert.DoesNotContain("MRef[Point]", result.Source, StringComparison.Ordinal);
        }
        finally
        {
            Directory.Delete(dir, true);
        }
    }
}
