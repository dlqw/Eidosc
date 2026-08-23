namespace Eidosc.Bindgen.Clang;

/// <summary>
/// malloc 标量缓冲提升（dense-memory 计划 Phase 2）。仅在整 TU 翻译模式（onlyFunctions
/// 为空）下启用：识别 <c>T* buf = malloc(n * sizeof(T))</c>（T 为标量元素）且使用封闭于
/// 白名单（下标读 <c>buf[i]</c>、下标写 <c>buf[i] = v</c>（含复合赋值/自增去糖后的写回）、
/// <c>free(buf)</c>）的局部，提升为 <c>Seq[T]</c> 承载——声明
/// <c>RuntimeArray.with_capacity[T](n)</c>、读经核心下标（非消耗）、写经
/// <c>RuntimeArray.set(mref buf)</c>（容量界内原地 store，越界 panic 与 C 堆越界同契约）、
/// free 翻译期消除（引用计数接管）。其余任何使用（传参、返回、指针算术、取址、比较、
/// 重绑别名）一律逃逸回 RawPtr 地板。calloc 不提升：读先于写要求 len == n 的零化缓冲，
/// with_capacity 只建 len == 0（eidos_array_new 已零化存储，但 get 按 len 界检查），
/// filled 为 O(n) 递归不适合作大缓冲建法。
/// </summary>
internal sealed partial class CBodyTranslator
{
    /// <summary>提升的标量缓冲：元素 Eidos 类型 + 容量（元素数）表达式 cursor。</summary>
    private sealed record PromotedBuffer(string ElementEidosType, ClangCursor CountExpr);

    /// <summary>提升事实：函数名 → 局部名 → 缓冲（名字遮蔽保守合并：同名任一逃逸即全部回落）。</summary>
    private sealed class BufferPromotionFacts
    {
        public Dictionary<string, Dictionary<string, PromotedBuffer>> Promoted { get; } = new(StringComparer.Ordinal);
    }

    private BufferPromotionFacts _bufferPromotions = new();

    /// <summary>对候选函数集合执行缓冲提升预扫描（函数体翻译前一次算出）。</summary>
    private void ApplyBufferPromotion(
        List<ClangCursor> functions,
        HashSet<string> systemHeaderFunctions,
        HashSet<string> defined)
    {
        var facts = new BufferPromotionFacts();
        foreach (var function in functions)
        {
            var name = _api.GetString(_api.GetCursorSpelling(function));
            if (!HasBody(function) || name == "main" || systemHeaderFunctions.Contains(name) ||
                !defined.Contains(name) || _api.CursorIsVariadic(function) != 0)
            {
                continue;
            }

            var body = Children(function).FirstOrDefault(static c => c.Kind == ClangCursorKind2.CompoundStmt);
            if (body.Kind == 0)
            {
                continue;
            }

            // 候选收集：T* buf = malloc(n * sizeof(T))，T 为标量元素。
            // 参数名不参与：C 允许局部遮蔽参数，Eidos 的参数重绑定语义不同。
            var parameterNames = new HashSet<string>(
                Children(function)
                    .Where(static c => (ClangCursorKind)c.Kind == ClangCursorKind.ParmDecl)
                    .Select(c => _api.GetString(_api.GetCursorSpelling(c))),
                StringComparer.Ordinal);
            var candidates = new Dictionary<string, PromotedBuffer>(StringComparer.Ordinal);
            CollectPromotableMallocLocals(body, candidates);
            foreach (var parameterName in parameterNames)
            {
                candidates.Remove(parameterName);
            }

            if (candidates.Count == 0)
            {
                continue;
            }

            // 使用白名单扫描：白名单形态之外出现候选裸引用即逃逸。
            var escaped = new HashSet<string>(StringComparer.Ordinal);
            ScanBufferUses(body, candidates, escaped, null);
            foreach (var escapedName in escaped)
            {
                candidates.Remove(escapedName);
            }

            if (candidates.Count > 0)
            {
                facts.Promoted[name] = candidates;
            }
        }

        _bufferPromotions = facts;
    }

    /// <summary>递归收集可提升的 malloc 局部（含 for 初始化位/嵌套块）。</summary>
    private void CollectPromotableMallocLocals(ClangCursor cursor, Dictionary<string, PromotedBuffer> candidates)
    {
        if ((ClangCursorKind)cursor.Kind == ClangCursorKind.VarDecl &&
            !IsStaticStorage(cursor) &&
            TryMatchPromotableMallocLocal(cursor, out var promoted))
        {
            candidates[_api.GetString(_api.GetCursorSpelling(cursor))] = promoted;
        }

        foreach (var child in Children(cursor))
        {
            CollectPromotableMallocLocals(child, candidates);
        }
    }

    /// <summary>
    /// 形态匹配：<c>T* buf = malloc(n * sizeof(T))</c>（两侧可互换；sizeof 也可为与元素
    /// 宽度一致的字节数字面量；malloc 调用可经 cast/括号包裹）。元素限定标量
    ///（Eidos Int/Float 承载；缓冲不跨 ABI，内部位宽无语义影响）。
    /// </summary>
    private bool TryMatchPromotableMallocLocal(ClangCursor varDecl, out PromotedBuffer? promoted)
    {
        promoted = null;
        var canonical = _api.GetCanonicalType(_api.GetCursorType(varDecl));
        if ((ClangTypeKind)canonical.Kind != ClangTypeKind.Pointer)
        {
            return false;
        }

        var pointee = _api.GetCanonicalType(_api.GetPointeeType(canonical));
        var elementMapping = MapType(pointee);
        if (elementMapping == null ||
            (elementMapping.EidosType != "Int" && elementMapping.EidosType != "Float"))
        {
            return false;
        }

        var elementSize = _api.TypeGetSizeOf(pointee);
        if (elementSize <= 0)
        {
            return false;
        }

        var initChildren = ValueChildren(varDecl);
        if (initChildren.Count != 1)
        {
            return false;
        }

        var call = UnwrapSingleChildExpr(initChildren[0]);
        if (call.Kind != ClangCursorKind2.CallExpr ||
            Children(call) is not { Count: 2 } callOperands ||
            _api.GetString(_api.GetCursorSpelling(callOperands[0])) != "malloc")
        {
            return false;
        }

        var product = UnwrapSingleChildExpr(callOperands[1]);
        if (product.Kind != ClangCursorKind2.BinaryOperator ||
            _api.GetString(_api.GetCursorSpelling(product)) != "*" ||
            Children(product) is not { Count: 2 } factors)
        {
            return false;
        }

        ClangCursor countExpr;
        if (IsBufferSizeFactor(factors[0], elementSize))
        {
            countExpr = UnwrapSingleChildExpr(factors[1]);
        }
        else if (IsBufferSizeFactor(factors[1], elementSize))
        {
            countExpr = UnwrapSingleChildExpr(factors[0]);
        }
        else
        {
            return false;
        }

        // 容量必须可辨（解包失败 = 形态异常，保守回落）。
        if (countExpr.Kind == 0)
        {
            return false;
        }

        promoted = new PromotedBuffer(elementMapping.EidosType, countExpr);
        return true;
    }

    /// <summary>malloc 容量因子判定：sizeof 形态（值须与元素宽度一致）或同值字节字面量。</summary>
    private bool IsBufferSizeFactor(ClangCursor factor, long elementSize)
    {
        var unwrapped = UnwrapSingleChildExpr(factor);
        if (unwrapped.Kind is ClangCursorKind2.UnaryOperator or ClangCursorKind2.UnaryExpr)
        {
            var tokens = Tokenize(unwrapped);
            if (tokens.FirstOrDefault(static token => token.Kind == ClangTokenKind.Keyword).Spelling != "sizeof")
            {
                return false;
            }

            var operands = Children(unwrapped);
            var size = EvaluateSizeof(unwrapped, operands.Count > 0 ? operands[0] : unwrapped);
            return size == elementSize;
        }

        return unwrapped.Kind == ClangCursorKind2.IntegerLiteral &&
            EvaluateConstantLong(unwrapped, out var bytes) &&
            bytes == elementSize;
    }

    /// <summary>clang 常量求值取整数值（容量字面量因子用）。</summary>
    private bool EvaluateConstantLong(ClangCursor cursor, out long value)
    {
        value = 0;
        var result = _api.CursorEvaluate(cursor);
        if (result == IntPtr.Zero)
        {
            return false;
        }

        try
        {
            value = _api.EvalResultGetAsLongLong(result);
            return true;
        }
        finally
        {
            _api.EvalResultDispose(result);
        }
    }

    /// <summary>
    /// 使用白名单扫描：下标基（读/写/复合共用 ArraySubscriptExpr 形态）与 free 实参
    /// 之外，候选的任何裸 DeclRefExpr 都算逃逸。ignoreName 豁免候选自身初始化器中的
    /// <c>sizeof(*buf)</c> 自引用（C 不求值上下文，非真实使用）。
    /// </summary>
    private void ScanBufferUses(
        ClangCursor cursor,
        Dictionary<string, PromotedBuffer> candidates,
        HashSet<string> escaped,
        string? ignoreName)
    {
        // 候选自身初始化器（如 sizeof(*buf) 自引用）不算逃逸：C 不求值上下文。
        if ((ClangCursorKind)cursor.Kind == ClangCursorKind.VarDecl)
        {
            var declName = _api.GetString(_api.GetCursorSpelling(cursor));
            var selfIgnore = candidates.ContainsKey(declName) ? declName : ignoreName;
            foreach (var child in Children(cursor))
            {
                ScanBufferUses(child, candidates, escaped, selfIgnore);
            }

            return;
        }

        switch (cursor.Kind)
        {
            case ClangCursorKind2.ArraySubscriptExpr:
            {
                var operands = Children(cursor);
                if (operands.Count == 2 && UnwrapPromotedBufferRef(operands[0], candidates) != null)
                {
                    // 基为提升缓冲：下标读/写/复合赋值共用此形态；索引表达式继续扫描。
                    ScanBufferUses(operands[1], candidates, escaped, ignoreName);
                    return;
                }

                break;
            }
            case ClangCursorKind2.CallExpr:
            {
                var operands = Children(cursor);
                if (operands.Count == 2 &&
                    _api.GetString(_api.GetCursorSpelling(operands[0])) == "free" &&
                    UnwrapPromotedBufferRef(operands[1], candidates) != null)
                {
                    return; // free(buf)：翻译期消除。
                }

                break;
            }
            case ClangCursorKind2.DeclRefExpr:
            {
                var spelling = _api.GetString(_api.GetCursorSpelling(cursor));
                if (spelling != ignoreName && candidates.ContainsKey(spelling))
                {
                    escaped.Add(spelling);
                }

                return;
            }
        }

        foreach (var child in Children(cursor))
        {
            ScanBufferUses(child, candidates, escaped, ignoreName);
        }
    }

    /// <summary>解包（括号/隐式转换/cast）后指向提升缓冲的裸引用名；非候选返回 null。</summary>
    private string? UnwrapPromotedBufferRef(ClangCursor cursor, Dictionary<string, PromotedBuffer> promoted)
    {
        var unwrapped = UnwrapSingleChildExpr(cursor);
        if (unwrapped.Kind != ClangCursorKind2.DeclRefExpr)
        {
            return null;
        }

        var spelling = _api.GetString(_api.GetCursorSpelling(unwrapped));
        return promoted.ContainsKey(spelling) ? spelling : null;
    }

    /// <summary>提升缓冲的下标元素写回：<c>RuntimeArray.set(mref buf)(i)(v)</c>（容量界内原地 store）。</summary>
    private string? TryFormatPromotedBufferElementStore(
        ClangCursor subscript,
        string valueText,
        FunctionContext context,
        TranslationState state)
    {
        var operands = Children(subscript);
        if (operands.Count != 2 ||
            UnwrapPromotedBufferRef(operands[0], context.PromotedBuffers) is not { } bufferName)
        {
            return null;
        }

        var indexText = TranslateExpression(operands[1], context, state);
        if (indexText == null)
        {
            return null;
        }

        state.MarkRuntimeArrayImport();
        return $"RuntimeArray.set(mref {EidosRefName(bufferName, context)})({indexText})({valueText})";
    }
}
