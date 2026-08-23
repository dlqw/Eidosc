using System.Text;

namespace Eidosc.Bindgen.Clang;

/// <summary>
/// 指针分类分析（dense-memory 计划 Phase 1）。仅在整 TU 翻译模式（onlyFunctions 为空）下启用：
/// <c>const R*</c> 值记录参数满足「只读使用、不逃逸、TU 内全部调用点可借用适配」时提升为
/// <c>Ref[R]</c>；任一条件破坏（写通过指针、取址、指针算术、比较、NULL 实参、转发给
/// 不可适配的调用点等）回退 RawPtr 地板。结论在函数体翻译前一次算出并写回
/// <see cref="TranslationState.FunctionParameters"/>，签名发射与调用点适配共享同一事实。
/// MRef 提升（T* 读写不逃逸）被后端 MRef 聚合重绑存储缺陷阻塞，暂不发射。
/// </summary>
internal sealed partial class CBodyTranslator
{
    /// <summary>指针使用扫描的角色上下文：只有成员基与解引用操作数允许裸参数引用。</summary>
    private enum PointerScanRole
    {
        Value,
        MemberBase,
        DerefOperand,
        AddressOfOperand,
        WriteTarget,

        /// <summary>整对象解引用写目标（*p = R{...}）——直接抵达参数根即逃逸
        ///（聚合整对象重绑经引用不支持，见 E1103；成员写经 MemberRefExpr 链
        /// 传播 WriteTarget，是 MRef 臂的允许形态）。</summary>
        WholeWriteTarget,
    }

    /// <summary>候选函数的可提升参数事实（函数名 → 参数序号 → (记录名, 借用种类)）。</summary>
    private sealed class PointerClassificationFacts
    {
        public Dictionary<string, Dictionary<int, (string Record, PointerKind Kind)>> BorrowParams { get; } = new(StringComparer.Ordinal);

        public Dictionary<string, List<string>> ParameterNames { get; } = new(StringComparer.Ordinal);

        public Dictionary<string, HashSet<string>> LocalNames { get; } = new(StringComparer.Ordinal);

        public Dictionary<string, Dictionary<string, int>> AddressTakenCounts { get; } = new(StringComparer.Ordinal);

        public List<(string Caller, string Callee, int ArgIndex, ClangCursor Arg)> CallEdges { get; } = [];
    }

    /// <summary>
    /// 对候选函数集合执行指针分类：先做体内使用白名单扫描与调用边收集，
    /// 再经不动点降级（调用点不可适配时逐轮剔除），最后把 Ref 结论写回参数映射。
    /// </summary>
    private void ApplyPointerClassification(
        List<ClangCursor> functions,
        HashSet<string> systemHeaderFunctions,
        HashSet<string> defined,
        TranslationState state)
    {
        var facts = new PointerClassificationFacts();
        foreach (var function in functions)
        {
            var name = _api.GetString(_api.GetCursorSpelling(function));
            if (!HasBody(function) || name == "main" || systemHeaderFunctions.Contains(name) ||
                !defined.Contains(name) || _api.CursorIsVariadic(function) != 0)
            {
                continue;
            }

            CollectPointerClassificationFacts(function, name, defined, facts);
        }

        // 调用点不动点：某参数的任一 TU 内调用点不可适配（NULL、全局取址、异记录、
        // 非借用形态）即降级；转发借用随被调方降级级联。
        while (true)
        {
            var demoted = false;

            // 盒化风险（每轮按当前分类态重算）：值记录局部的任一 &x 流向
            // 非借用分类位（RawPtr 被调方 / 外部调用——后者体现为计数残差）
            // 都会触发盒化重译，使后续 mref 适配失效——该局部的 MRef 适配降级。
            var boxRiskLocals = new Dictionary<string, HashSet<string>>(StringComparer.Ordinal);
            foreach (var grouping in facts.CallEdges.GroupBy(static edge => edge.Caller))
            {
                var caller = grouping.Key;
                if (!facts.AddressTakenCounts.TryGetValue(caller, out var counts))
                {
                    continue;
                }

                var adaptedUses = new Dictionary<string, int>(StringComparer.Ordinal);
                foreach (var (_, callee, argIndex, arg) in grouping)
                {
                    if (!facts.BorrowParams.TryGetValue(callee, out var calleeParams) ||
                        !calleeParams.ContainsKey(argIndex))
                    {
                        continue;
                    }

                    if (UnwrapSingleChildExpr(arg) is { } unwrapped &&
                        unwrapped.Kind == ClangCursorKind2.UnaryOperator &&
                        Tokenize(unwrapped).FirstOrDefault(static token => token.Kind == ClangTokenKind.Punctuation).Spelling == "&" &&
                        Children(unwrapped) is { Count: 1 } operandList &&
                        UnwrapSingleChildExpr(operandList[0]) is { Kind: ClangCursorKind2.DeclRefExpr } taken)
                    {
                        var takenName = _api.GetString(_api.GetCursorSpelling(taken));
                        adaptedUses[takenName] = adaptedUses.GetValueOrDefault(takenName) + 1;
                    }
                }

                var risky = new HashSet<string>(
                    counts.Where(static pair => pair.Value > 0)
                        .Where(pair => pair.Value - adaptedUses.GetValueOrDefault(pair.Key) > 0)
                        .Select(static pair => pair.Key),
                    StringComparer.Ordinal);
                if (risky.Count > 0)
                {
                    boxRiskLocals[caller] = risky;
                }
            }

            foreach (var (caller, callee, argIndex, arg) in facts.CallEdges)
            {
                if (facts.BorrowParams.TryGetValue(callee, out var calleeParams) &&
                    calleeParams.TryGetValue(argIndex, out var borrow))
                {
                    if (!IsAdaptableBorrowArgument(arg, caller, borrow.Record, borrow.Kind, facts, boxRiskLocals))
                    {
                        calleeParams.Remove(argIndex);
                        demoted = true;
                    }

                    continue;
                }

                // 反向约束：转发（裸参数引用）到未分类（RawPtr 地板）的被调位——
                // 借用绑定无法以原形态传给 RawPtr 参数，调用方参数随之降级。
                var forwardedSpelling = UnwrapSingleChildExpr(arg) is { Kind: ClangCursorKind2.DeclRefExpr } forwarded
                    ? _api.GetString(_api.GetCursorSpelling(forwarded))
                    : null;
                if (forwardedSpelling != null &&
                    facts.BorrowParams.TryGetValue(caller, out var callerParams) &&
                    facts.ParameterNames.TryGetValue(caller, out var callerParamNames))
                {
                    for (var i = 0; i < callerParamNames.Count; i++)
                    {
                        if (callerParamNames[i] == forwardedSpelling &&
                            callerParams.Remove(i))
                        {
                            demoted = true;
                        }
                    }
                }
            }

            if (!demoted)
            {
                break;
            }
        }

        foreach (var (name, indices) in facts.BorrowParams)
        {
            if (!state.FunctionParameters.TryGetValue(name, out var mappings))
            {
                continue;
            }

            var rewritten = new List<CTypeMapping>(mappings);
            foreach (var (index, borrow) in indices)
            {
                if (index < rewritten.Count)
                {
                    rewritten[index] = rewritten[index] with
                    {
                        EidosType = borrow.Kind == PointerKind.MRef ? $"MRef[{borrow.Record}]" : $"Ref[{borrow.Record}]",
                        PointerKind = borrow.Kind,
                    };
                    // 签名引用记录类型：标记已用（仅经指针使用的记录否则不发射声明，
                    // 落成 Undefined identifier）。
                    _usedRecords.Add(borrow.Record);
                }
            }

            state.FunctionParameters[name] = rewritten;
        }
    }

    /// <summary>
    /// 单个函数的事实收集：候选参数（const R* 可映射值记录）、体内使用白名单、
    /// 局部/参数名集合（&amp;x 适配性判定）、指向候选函数的调用边。
    /// </summary>
    private void CollectPointerClassificationFacts(
        ClangCursor function,
        string name,
        IReadOnlySet<string> defined,
        PointerClassificationFacts facts)
    {
        var children = Children(function);
        var body = children.FirstOrDefault(static c => c.Kind == ClangCursorKind2.CompoundStmt);
        var candidateParams = new Dictionary<string, (string Record, bool IsConst)>(StringComparer.Ordinal); // 参数名 → (记录名, const 性)
        var paramNamesByIndex = new List<string>();
        foreach (var child in children)
        {
            if ((ClangCursorKind)child.Kind != ClangCursorKind.ParmDecl)
            {
                continue;
            }

            var paramName = _api.GetString(_api.GetCursorSpelling(child));
            paramNamesByIndex.Add(paramName);
            if (TryGetValueRecordPointee(child, out var record, out var isConst))
            {
                candidateParams[paramName] = (record, isConst);
            }
        }

        facts.ParameterNames[name] = paramNamesByIndex;
        if (body.Kind == 0)
        {
            return;
        }

        // 局部名与调用约束边的收集不依赖本函数是否有候选参数——没有候选参数的
        // 调用方同样约束被调方分类（&局部 可适配、NULL/表达式 降级）。
        var locals = facts.LocalNames[name] = new HashSet<string>(StringComparer.Ordinal);
        locals.UnionWith(paramNamesByIndex);
        var escaped = new HashSet<string>(StringComparer.Ordinal);
        var scan = new PointerUseScan(name, candidateParams, locals, escaped, defined);
        ScanPointerUses(body, PointerScanRole.Value, scan);
        var byIndex = new Dictionary<int, (string Record, PointerKind Kind)>();
        for (var i = 0; i < paramNamesByIndex.Count; i++)
        {
            if (!candidateParams.TryGetValue(paramNamesByIndex[i], out var candidate) ||
                escaped.Contains(paramNamesByIndex[i]))
            {
                continue;
            }

            // 分类（dense-memory 规则）：const 只读 → Ref；非 const（读/成员写）
            // → MRef；const 且被成员写（cast 去 const）保持 RawPtr 地板。
            if (candidate.IsConst)
            {
                if (!scan.MemberWritten.Contains(paramNamesByIndex[i]))
                {
                    byIndex[i] = (candidate.Record, PointerKind.Ref);
                }
            }
            else
            {
                byIndex[i] = (candidate.Record, PointerKind.MRef);
            }
        }

        // 调用约束边无条件登记：无候选参数的调用方同样约束被调方（NULL/全局/表达式降级）。
        facts.CallEdges.AddRange(scan.Edges);
        facts.AddressTakenCounts[name] = scan.AddressTakenCounts;
        if (byIndex.Count == 0)
        {
            return;
        }

        facts.BorrowParams[name] = byIndex;
    }

    /// <summary>
    /// 形参是 <c>R*</c> 且 R 为可映射值记录：给出记录 Eidos 名与 const 性
    ///（const 判定用按书写的 pointee——canonical 会抹除限定）。
    /// </summary>
    private bool TryGetValueRecordPointee(ClangCursor paramCursor, out string recordEidosName, out bool isConst)
    {
        recordEidosName = string.Empty;
        isConst = false;
        var cursorType = _api.GetCursorType(paramCursor);
        var canonical = _api.GetCanonicalType(cursorType);
        if ((ClangTypeKind)canonical.Kind != ClangTypeKind.Pointer)
        {
            return false;
        }

        var pointeeAsWritten = _api.GetPointeeType(cursorType);
        if (pointeeAsWritten.Kind == 0)
        {
            return false;
        }

        isConst = _api.IsConstQualifiedType(pointeeAsWritten) != 0;
        return TryResolveMappableRecord(
            _api.GetCanonicalType(_api.GetPointeeType(canonical)),
            out recordEidosName);
    }

    /// <summary>记录 clang 类型 → 统一命名的可映射值记录（不可映射/匿名/联合返回
    /// false——联合的字段别名语义必须经 C 侧 accessor，值投影会丢失 punning）。</summary>
    private bool TryResolveMappableRecord(ClangType canonicalRecord, out string recordEidosName)
    {
        recordEidosName = string.Empty;
        var spelling = _api.GetString(_api.GetTypeSpelling(canonicalRecord));
        if (spelling.StartsWith("union", StringComparison.Ordinal))
        {
            return false;
        }

        var recordName = RecordNameFromSpelling(spelling);
        if (recordName.Length == 0)
        {
            return false;
        }

        if (_records.TryGetValue(recordName, out var record) && record.Mappable)
        {
            recordEidosName = record.EidosName;
            return true;
        }

        return false;
    }

    /// <summary>单函数扫描累积状态（候选参数、逃逸集、局部名、定义名集、调用约束边）。</summary>
    private sealed class PointerUseScan(
        string functionName,
        Dictionary<string, (string Record, bool IsConst)> candidateParams,
        HashSet<string> locals,
        HashSet<string> escaped,
        IReadOnlySet<string> definedNames)
    {
        public string FunctionName { get; } = functionName;

        public Dictionary<string, (string Record, bool IsConst)> CandidateParams { get; } = candidateParams;

        public HashSet<string> Locals { get; } = locals;

        public HashSet<string> Escaped { get; } = escaped;

        public IReadOnlySet<string> DefinedNames { get; } = definedNames;

        /// <summary>经成员链写入的候选参数（p->m = v 的根）——MRef 臂的成员写白名单。</summary>
        public HashSet<string> MemberWritten { get; } = new(StringComparer.Ordinal);

        /// <summary>局部被取址次数（&x 任意形态）：值记录局部多次取址意味着可能
        /// 触发盒化重译（&x 传 RawPtr 被调方）——盒化后绑定变地址，mref 适配失效。</summary>
        public Dictionary<string, int> AddressTakenCounts { get; } = new(StringComparer.Ordinal);

        public List<(string Caller, string Callee, int ArgIndex, ClangCursor Arg)> Edges { get; } = [];
    }

    /// <summary>
    /// 体内指针使用白名单扫描。允许：p-&gt;m 成员基、(*p) 解引用读、p 转发给同记录已分类调用点；
    /// 其余任何角色（取址、算术/比较、下标基、赋值目标、返回、条件、初始化）标记逃逸。
    /// 声明位收集 VarDecl 局部名。非直接命名调用（函数指针等）实参按值扫描——裸参数即逃逸。
    /// </summary>
    private void ScanPointerUses(ClangCursor cursor, PointerScanRole role, PointerUseScan scan)
    {
        if (cursor.Kind is ClangCursorKind2.UnexposedExpr or ClangCursorKind2.ParenExpr or ClangCursorKind2.CStyleCastExpr)
        {
            var inner = Children(cursor);
            if (inner.Count == 1)
            {
                ScanPointerUses(inner[0], role, scan);
                return;
            }
        }

        switch (cursor.Kind)
        {
            case ClangCursorKind2.DeclRefExpr:
            {
                var spelling = _api.GetString(_api.GetCursorSpelling(cursor));
                if (scan.CandidateParams.ContainsKey(spelling) &&
                    role is not (PointerScanRole.MemberBase or PointerScanRole.DerefOperand))
                {
                    if (role == PointerScanRole.WriteTarget)
                    {
                        // 经成员链的写目标根（p->m = v）：MRef 臂的白名单形态。
                        scan.MemberWritten.Add(spelling);
                        return;
                    }

                    scan.Escaped.Add(spelling);
                }

                return;
            }

            case var _ when (ClangCursorKind)cursor.Kind == ClangCursorKind.VarDecl:
            {
                scan.Locals.Add(_api.GetString(_api.GetCursorSpelling(cursor)));
                foreach (var child in Children(cursor))
                {
                    ScanPointerUses(child, PointerScanRole.Value, scan);
                }

                return;
            }

            case ClangCursorKind2.MemberRefExpr:
            {
                var operands = Children(cursor);
                if (operands.Count != 1)
                {
                    return;
                }

                // p->m = v / &p->m：写目标与取址角色沿链传到根（根上的参数引用逃逸）；
                // 其余（读位）成员基允许。
                var nextRole = role is PointerScanRole.WriteTarget or PointerScanRole.AddressOfOperand
                    ? role
                    : PointerScanRole.MemberBase;
                ScanPointerUses(operands[0], nextRole, scan);
                return;
            }

            case ClangCursorKind2.UnaryOperator:
            {
                var operands = Children(cursor);
                if (operands.Count != 1)
                {
                    return;
                }

                // 一元 op 经 token 化取首个标点（GetCursorSpelling 对一元游标不返回运算符）。
                var op = Tokenize(cursor).FirstOrDefault(static token => token.Kind == ClangTokenKind.Punctuation).Spelling;
                PointerScanRole nextRole;
                if (op == "&")
                {
                    nextRole = PointerScanRole.AddressOfOperand;

                    // 记录局部取址次数（盒化风险判定用）。
                    var addressOperand = UnwrapSingleChildExpr(operands[0]);
                    if (addressOperand.Kind == ClangCursorKind2.DeclRefExpr)
                    {
                        var addressName = _api.GetString(_api.GetCursorSpelling(addressOperand));
                        scan.AddressTakenCounts[addressName] = scan.AddressTakenCounts.GetValueOrDefault(addressName) + 1;
                    }
                }
                else if (op == "*" && role == PointerScanRole.WriteTarget)
                {
                    // *p = v：整对象解引用写——操作数按整写目标扫描（根上参数引用逃逸）。
                    nextRole = PointerScanRole.WholeWriteTarget;
                }
                else if (op == "*")
                {
                    // *p 读：值位降为解引用操作数（裸参数引用放行）；取址角色保持。
                    nextRole = role is PointerScanRole.AddressOfOperand
                        ? role
                        : PointerScanRole.DerefOperand;
                }
                else
                {
                    // p++/--p/-p/!p 等：按值扫描，裸参数引用逃逸。
                    nextRole = PointerScanRole.Value;
                }

                ScanPointerUses(operands[0], nextRole, scan);
                return;
            }

            case ClangCursorKind2.BinaryOperator or ClangCursorKind2.CompoundAssignOperator:
            {
                var operands = Children(cursor);
                if (operands.Count != 2)
                {
                    foreach (var child in operands)
                    {
                        ScanPointerUses(child, PointerScanRole.Value, scan);
                    }

                    return;
                }

                var op = _api.GetString(_api.GetCursorSpelling(cursor));
                // 赋值/复合赋值：LHS 是写目标（比较 ==/!=/<=/>= 同样以 '=' 结尾，须排除，
                // 否则 p->m == p->n 这类只读比较会沿写角色误判逃逸）。
                var isAssignment = op is "=" or "+=" or "-=" or "*=" or "/=" or "%=" or
                    "&=" or "|=" or "^=" or "<<=" or ">>=";
                ScanPointerUses(operands[0], isAssignment ? PointerScanRole.WriteTarget : PointerScanRole.Value, scan);
                ScanPointerUses(operands[1], PointerScanRole.Value, scan);
                return;
            }

            case ClangCursorKind2.CallExpr:
            {
                var operands = Children(cursor);
                if (operands.Count == 0)
                {
                    return;
                }

                var callee = UnwrapSingleChildExpr(operands[0]);
                var calleeName = callee.Kind == ClangCursorKind2.DeclRefExpr
                    ? _api.GetString(_api.GetCursorSpelling(callee))
                    : string.Empty;
                var internalCallee = calleeName.Length > 0 && scan.DefinedNames.Contains(calleeName);

                // 被调表达式本身要扫描：函数指针成员调用（h->op(...)）的候选基成员链
                // 标记逃逸——经借用投影的 Cfn 成员直呼无翻译通道，保持 RawPtr 地板。
                if (callee.Kind == ClangCursorKind2.MemberRefExpr)
                {
                    var calleeChainRoot = callee;
                    while (calleeChainRoot.Kind == ClangCursorKind2.MemberRefExpr)
                    {
                        var chainOperands = Children(calleeChainRoot);
                        if (chainOperands.Count != 1)
                        {
                            break;
                        }

                        calleeChainRoot = UnwrapSingleChildExpr(chainOperands[0]);
                    }

                    if (calleeChainRoot.Kind == ClangCursorKind2.DeclRefExpr)
                    {
                        var rootSpelling = _api.GetString(_api.GetCursorSpelling(calleeChainRoot));
                        if (scan.CandidateParams.ContainsKey(rootSpelling))
                        {
                            scan.Escaped.Add(rootSpelling);
                        }
                    }
                }
                for (var i = 1; i < operands.Count; i++)
                {
                    var unwrapped = UnwrapSingleChildExpr(operands[i]);
                    if (internalCallee && unwrapped.Kind == ClangCursorKind2.DeclRefExpr &&
                        scan.CandidateParams.ContainsKey(_api.GetString(_api.GetCursorSpelling(unwrapped))))
                    {
                        // 转发借用：可适配性由不动点按被调方分类裁决（同记录才放行）。
                        scan.Edges.Add((scan.FunctionName, calleeName, i - 1, operands[i]));
                        continue;
                    }

                    // 内部调用的任意实参形态都约束被调方：NULL/全局取址/表达式不可适配
                    // 即降级（避免翻译期失败级联禁译调用方）。实参仍按值扫描——
                    // 其中裸候选参数引用（如 &p->m 的根）标记调用方逃逸。
                    if (internalCallee)
                    {
                        scan.Edges.Add((scan.FunctionName, calleeName, i - 1, operands[i]));
                    }

                    ScanPointerUses(operands[i], PointerScanRole.Value, scan);
                }

                return;
            }

            default:
            {
                foreach (var child in Children(cursor))
                {
                    ScanPointerUses(child, PointerScanRole.Value, scan);
                }

                return;
            }
        }
    }

    /// <summary>
    /// 调用实参的借用适配判定（不动点阶段）：&amp;局部（同记录；MRef 仅限局部——
    /// 值记录参数绑定不可变，mref 需可变位）、同种类同记录已分类参数转发。
    /// </summary>
    private bool IsAdaptableBorrowArgument(
        ClangCursor argument,
        string caller,
        string record,
        PointerKind kind,
        PointerClassificationFacts facts,
        IReadOnlyDictionary<string, HashSet<string>> boxRiskLocals)
    {
        var unwrapped = UnwrapSingleChildExpr(argument);
        if (unwrapped.Kind == ClangCursorKind2.DeclRefExpr)
        {
            var spelling = _api.GetString(_api.GetCursorSpelling(unwrapped));
            if (facts.BorrowParams.TryGetValue(caller, out var callerParams) &&
                facts.ParameterNames.TryGetValue(caller, out var callerParamNames))
            {
                for (var i = 0; i < callerParamNames.Count; i++)
                {
                    if (callerParamNames[i] == spelling &&
                        callerParams.TryGetValue(i, out var forwarded) &&
                        forwarded.Record == record &&
                        forwarded.Kind == kind)
                    {
                        return true;
                    }
                }
            }

            return false;
        }

        if (unwrapped.Kind == ClangCursorKind2.UnaryOperator &&
            Tokenize(unwrapped).FirstOrDefault(static token => token.Kind == ClangTokenKind.Punctuation).Spelling == "&")
        {
            var operandList = Children(unwrapped);
            if (operandList.Count != 1)
            {
                return false;
            }

            var operand = UnwrapSingleChildExpr(operandList[0]);
            if (operand.Kind != ClangCursorKind2.DeclRefExpr)
            {
                return false;
            }

            var spelling = _api.GetString(_api.GetCursorSpelling(operand));
            if (!facts.LocalNames.TryGetValue(caller, out var callerLocals) ||
                !callerLocals.Contains(spelling) ||
                !TryResolveMappableRecord(
                    _api.GetCanonicalType(_api.GetCursorType(operand)),
                    out var operandRecord) ||
                operandRecord != record)
            {
                return false;
            }

            // MRef 调用方需可变位：值记录参数绑定不可变，仅限（C2E 一律 mut 的）局部。
            if (kind == PointerKind.MRef &&
                facts.ParameterNames.TryGetValue(caller, out var callerParams2) &&
                callerParams2.Contains(spelling))
            {
                return false;
            }

            // 盒化风险：任一 &x 流向非借用位（触发盒化重译，绑定改持地址后
            // mref 适配失效）——该局部的 MRef 适配降级。
            if (kind == PointerKind.MRef &&
                boxRiskLocals.TryGetValue(caller, out var risky) &&
                risky.Contains(spelling))
            {
                return false;
            }

            return true;
        }

        return false;
    }

    /// <summary>剥掉单子表达式包裹（括号/隐式转换/cast）。</summary>
    private ClangCursor UnwrapSingleChildExpr(ClangCursor cursor)
    {
        var current = cursor;
        while (current.Kind is ClangCursorKind2.UnexposedExpr or ClangCursorKind2.ParenExpr or ClangCursorKind2.CStyleCastExpr)
        {
            var inner = Children(current);
            if (inner.Count != 1)
            {
                break;
            }

            current = inner[0];
        }

        return current;
    }

    /// <summary>
    /// Ref 借用参数头的成员读（p-&gt;a.b）：发射 <c>(*p).a.b</c> 值投影，
    /// 不经 accessor shim / Ffi。成员链每级必须是当前记录的字段（标量或嵌套记录），
    /// 不可投影时返回 null 由调用方回退 RawPtr accessor 路径。
    /// </summary>
    private string? TryFormatRefBorrowMemberRead(
        ClangCursor head,
        List<string> members,
        FunctionContext context)
    {
        var headName = _api.GetString(_api.GetCursorSpelling(head));
        if (!context.VarTypes.TryGetValue(headName, out var mapping) || !mapping.IsBorrow)
        {
            return null;
        }

        var recordName = mapping.RecordName!;
        var projection = new StringBuilder($"(*{EidosRefName(headName, context)})");
        foreach (var member in members)
        {
            var field = TryGetMemberField(recordName, member);
            if (field == null)
            {
                return null;
            }

            projection.Append($".{SanitizeIdent(field.Name)}");
            if (_records.ContainsKey(field.EidosType))
            {
                recordName = field.EidosType;
            }
            else if (member != members[^1])
            {
                // 中间成员非记录则无法继续下钻。
                return null;
            }
        }

        return projection.ToString();
    }

    /// <summary>
    /// 借用参数头的成员写（p-&gt;m1.m2 = v，MRef 臂）：发射 <c>(*p).m1.m2 = v</c>
    /// 经解引用位的字段写。成员链与读路径同规则（每级可投影），不可投影返回 null
    /// 由调用方回退 accessor 路径。
    /// </summary>
    private string? TryFormatRefBorrowMemberWrite(
        ClangCursor head,
        List<string> members,
        string assigned,
        FunctionContext context)
    {
        var projection = TryFormatRefBorrowMemberRead(head, members, context);
        return projection == null ? null : $"{projection} = {assigned}";
    }

    /// <summary>
    /// 调用点的借用实参适配：&amp;局部（同记录值记录）→ <c>ref/mref 局部</c>；
    /// 同种类同记录已分类参数（转发）原样传递。
    /// </summary>
    private bool TryAdaptRefBorrowArgument(
        ClangCursor argument,
        CTypeMapping parameter,
        FunctionContext context,
        out string adapted)
    {
        adapted = string.Empty;
        var unwrapped = UnwrapSingleChildExpr(argument);
        if (unwrapped.Kind == ClangCursorKind2.UnaryOperator &&
            Tokenize(unwrapped).FirstOrDefault(static token => token.Kind == ClangTokenKind.Punctuation).Spelling == "&")
        {
            var operandList = Children(unwrapped);
            if (operandList.Count != 1)
            {
                return false;
            }

            var operand = UnwrapSingleChildExpr(operandList[0]);
            if (operand.Kind != ClangCursorKind2.DeclRefExpr)
            {
                return false;
            }

            var operandName = _api.GetString(_api.GetCursorSpelling(operand));
            if (context.VarTypes.TryGetValue(operandName, out var operandMapping) &&
                IsValueRecord(operandMapping) &&
                operandMapping.RecordName == parameter.RecordName)
            {
                // MRef 调用方需可变位：C2E 值记录局部一律 mut（参数绑定不可变，
                // 预扫描的适配性判定已排除——此处保守复核）。
                if (parameter.PointerKind == PointerKind.MRef &&
                    context.ParameterNames.Contains(operandName))
                {
                    return false;
                }

                var prefix = parameter.PointerKind == PointerKind.MRef ? "mref" : "ref";
                adapted = $"{prefix} {EidosRefName(operandName, context)}";
                return true;
            }

            return false;
        }

        if (unwrapped.Kind == ClangCursorKind2.DeclRefExpr)
        {
            var operandName = _api.GetString(_api.GetCursorSpelling(unwrapped));
            if (context.VarTypes.TryGetValue(operandName, out var operandMapping) &&
                operandMapping.IsBorrow &&
                operandMapping.PointerKind == parameter.PointerKind &&
                operandMapping.RecordName == parameter.RecordName)
            {
                adapted = EidosRefName(operandName, context);
                return true;
            }
        }

        return false;
    }
}
