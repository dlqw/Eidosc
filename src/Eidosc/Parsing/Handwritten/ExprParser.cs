using System.Globalization;
using System.Numerics;
using Eidosc.Ast;
using Eidosc.Ast.Declarations;
using Eidosc.Ast.Expressions;
using Eidosc.Ast.Patterns;
using Eidosc.Ast.Types;
using Eidosc.Diagnostic;
using Eidosc.Pipeline;
using Eidosc.Syntax;
using Eidosc.Utils;

namespace Eidosc.Parsing.Handwritten;

public sealed partial class ExprParser(ParserContext ctx, PatternParser patternParser, TypeParser typeParser)
{
    public ExprParser(ParserContext ctx) : this(ctx, new PatternParser(ctx), new TypeParser(ctx)) { }

    private bool _allowLambda = true;
    private bool _allowRecordConstructor = true;
    private readonly Stack<HashSet<string>> _mutableBlockBindings = new();

    public EidosAstNode ParseExpr()
    {
        return ParseExpr(0);
    }

    public EidosAstNode ParseExpr(bool stopAtBitBar)
    {
        return ParseExpr(0, _allowLambda, stopAtBitBar);
    }

    public EidosAstNode ParseExpr(int minPrec)
    {
        return ParseExpr(minPrec, _allowLambda);
    }

    public EidosAstNode ParseExpr(int minPrec, bool allowLambda)
    {
        return ParseExpr(minPrec, allowLambda, stopAtBitBar: false);
    }

    /// <summary>
    /// stopAtBitBar：本调用层的二元循环遇 `|` 停止（不按位或消费），仅沿二元/赋值右操作数
    /// 递归传播；括号等新表达式上下文自然复位。供列表推导 `[e | quals]` 与决策表键列表
    /// `| k1 | k2` 区分分隔符与位或。
    /// </summary>
    public EidosAstNode ParseExpr(int minPrec, bool allowLambda, bool stopAtBitBar)
    {
        var prevLambda = _allowLambda;
        _allowLambda = allowLambda;
        try
        {
            var startToken = ctx.Current;
            var left = ParsePrefix();

            while (true)
            {
                if (!ctx.IsNameFirstSyntax && ctx.Check(":=") && Precedence.Assign >= minPrec)
                {
                    ctx.Advance();
                    var value = ParseExpr(Precedence.Assign, _allowLambda, stopAtBitBar);
                    var assignment = new Assignment();
                    assignment.SetSpan(ctx.SpanFrom(startToken));
                    assignment.SetTargetExpression(left);
                    assignment.SetValue(value);
                    left = assignment;
                    continue;
                }

                var text = ctx.GetText();

                // Check built-in operators before custom symbolic operators; some built-ins
                // are tokenized through the operatorIdentifier terminal for compatibility.
                var builtinPrec = Precedence.TryGetBinary(text);
                var isCustomOperator = builtinPrec == null && TokenKind.IsOperatorIdentifier(ctx.Current);
                var prec = builtinPrec ?? (isCustomOperator
                    ? new PrecEntry(Precedence.Additive, Assoc.Left)
                    : null);
                if (stopAtBitBar && text == WellKnownStrings.Operators.BitOr)
                {
                    break;
                }

                if (prec == null || prec.Value.Level < minPrec)
                    break;

                var (level, assoc) = prec.Value;
                ctx.Advance(); // consume operator

                var nextMinPrec = assoc == Assoc.Right ? level : level + 1;
                var right = ParseExpr(nextMinPrec, _allowLambda, stopAtBitBar);

                if (isCustomOperator)
                {
                    var infixCall = new InfixCallExpr();
                    infixCall.SetSpan(ctx.SpanFrom(startToken));
                    infixCall.SetLeft(left);
                    infixCall.SetFunctionName(text);
                    infixCall.SetRight(right);
                    left = infixCall;
                    continue;
                }

                var binary = new BinaryExpr();
                binary.SetSpan(ctx.SpanFrom(startToken));
                binary.SetLeft(left);
                binary.SetOperator(MapBinaryOp(text));
                binary.SetRight(right);
                left = binary;
            }

            if (minPrec <= Precedence.Selection &&
                (ctx.Check(WellKnownStrings.Keywords.Then) || ctx.Check(WellKnownStrings.Keywords.Else)))
            {
                left = ParseSelectionSuffix(startToken, left);
            }

            return left;
        }
        finally
        {
            _allowLambda = prevLambda;
        }
    }

    public EidosAstNode ParseExprNoLambda()
    {
        return ParseExpr(0, false);
    }

    public EidosAstNode ParseExprNoLambda(bool stopAtBitBar)
    {
        return ParseExpr(0, false, stopAtBitBar);
    }

    private SelectionExpr ParseSelectionSuffix(Token startToken, EidosAstNode subject)
    {
        var selection = new SelectionExpr();
        selection.SetSubject(subject);

        if (ctx.Match(WellKnownStrings.Keywords.Then))
        {
            var (thenArm, thenPlaceholders) = ParseSelectionArm(allowNestedSelection: false);
            selection.SetThenArm(thenArm, thenPlaceholders);
            if (ctx.Match(WellKnownStrings.Keywords.Else))
            {
                var (elseArm, elsePlaceholders) = ParseSelectionArm(allowNestedSelection: true);
                selection.SetElseArm(elseArm, elsePlaceholders);
            }
        }
        else
        {
            ctx.Expect(WellKnownStrings.Keywords.Else);
            var (elseArm, elsePlaceholders) = ParseSelectionArm(allowNestedSelection: false);
            selection.SetElseArm(elseArm, elsePlaceholders);
        }

        selection.SetSpan(ctx.SpanFrom(startToken));
        return selection;
    }

    private (EidosAstNode Arm, IReadOnlyDictionary<int, SourceSpan> Placeholders) ParseSelectionArm(bool allowNestedSelection)
    {
        var arm = ParseExpr(allowNestedSelection ? Precedence.Selection : Precedence.Selection + 1);
        var placeholders = new Dictionary<int, SourceSpan>();
        CollectSelectionPlaceholders(arm, placeholders);
        return (arm, placeholders);
    }

    private static void CollectSelectionPlaceholders(
        EidosAstNode node,
        Dictionary<int, SourceSpan> placeholders)
    {
        if (node is IdentifierExpr identifier &&
            SelectionPlaceholderSyntax.TryParse(identifier.Name, out var index, out _))
        {
            placeholders.TryAdd(index, identifier.Span);
            return;
        }

        if (node is SelectionExpr nestedSelection)
        {
            if (nestedSelection.Subject != null)
            {
                CollectSelectionPlaceholders(nestedSelection.Subject, placeholders);
            }
            return;
        }

        foreach (var child in AstStableNodeTraversal.GetStructuralChildren(node))
        {
            CollectSelectionPlaceholders(child, placeholders);
        }
    }

    /// <summary>
    /// 把解析期字面量错误（越界/未知转义/非法字符）上报为 E4016 诊断。
    /// </summary>
    private static void ReportLiteralError(ParserContext ctx, LiteralExpr lit)
    {
        if (lit.ErrorMessage != null)
        {
            ctx.Error(lit.ErrorMessage, "E4016", lit.Span.Location);
        }
    }

    /// <summary>
    /// 把字节字符串 `b"..."` 展开为 <see cref="Seq[T]"/> 对应的 UInt8 列表字面量。
    /// </summary>
    private static EidosAstNode ExpandByteString(ParserContext ctx, string rawText, SourceSpan span)
    {
        var list = new ListExpr();
        list.SetSpan(span);

        var bytes = new List<int>();
        int innerStart = 2; // 跳过 b"
        int innerEnd = rawText.Length - 1;

        for (int i = innerStart; i < innerEnd; i++)
        {
            char c = rawText[i];
            int code;
            if (c == '\\' && i + 1 < innerEnd)
            {
                char esc = rawText[i + 1];
                switch (esc)
                {
                    case 'n': code = '\n'; i += 1; break;
                    case 'r': code = '\r'; i += 1; break;
                    case 't': code = '\t'; i += 1; break;
                    case '0': code = '\0'; i += 1; break;
                    case '\\': code = '\\'; i += 1; break;
                    case '"': code = '"'; i += 1; break;
                    case '\'': code = '\''; i += 1; break;
                    case 'a': code = '\a'; i += 1; break;
                    case 'b': code = '\b'; i += 1; break;
                    case 'v': code = '\v'; i += 1; break;
                    case 'f': code = '\f'; i += 1; break;
                    case 'u' when i + 2 < innerEnd && rawText[i + 2] == '{':
                    {
                        int close = rawText.IndexOf('}', i + 3);
                        if (close < 0 || close >= innerEnd ||
                            !int.TryParse(
                                rawText.AsSpan(i + 3, close - (i + 3)),
                                NumberStyles.HexNumber,
                                CultureInfo.InvariantCulture,
                                out code) ||
                            code is < 0 or > 0xFF)
                        {
                            ctx.Error("invalid or out-of-range byte string unicode escape \\u{...}", "E4016", span.Location);
                            return list;
                        }

                        i = close;
                        break;
                    }
                    default:
                        ctx.Error($"unknown escape sequence '\\{esc}' in byte string", "E4016", span.Location);
                        return list;
                }
            }
            else if (c >= 0x80)
            {
                ctx.Error("byte string may only contain ASCII characters or escapes", "E4016", span.Location);
                return list;
            }
            else
            {
                code = c;
            }

            bytes.Add(code);
        }

        foreach (int b in bytes)
        {
            var elem = new LiteralExpr();
            elem.SetSpan(span);
            elem.SetValueAndKind((byte)b, LiteralKind.Integer, LiteralTypeSuffix.UInt8);
            list.AddElement(elem);
        }

        return list;
    }

    /// <summary>
    /// `-` + 有符号整数同后缀字面量的折叠：允许 Int8 的 -128 这类最小值。
    /// 仅当该字面量解析时已因「正数幅度超 Max」置错、且幅度 ≤ |Min| 才触发。
    /// </summary>
    private static LiteralExpr? FuseNegativeLiteral(EidosAstNode operand)
    {
        if (operand is not LiteralExpr lit ||
            lit.Kind != LiteralKind.Integer ||
            lit.TypeSuffix == LiteralTypeSuffix.None ||
            !LiteralSuffixTable.IsSigned(lit.TypeSuffix) ||
            lit.ErrorMessage == null ||
            !lit.TryGetBigIntegerMagnitude(out BigInteger mag) ||
            !LiteralSuffixTable.TryGetBigIntegerSignedMinMagnitude(lit.TypeSuffix, lit.IntegerSuffixWidth ?? 0, out BigInteger minMag) ||
            mag > minMag)
        {
            return null;
        }

        object value;
        if (lit.TypeSuffix == LiteralTypeSuffix.IntArbitrary)
        {
            value = -mag;
        }
        else if (lit.TypeSuffix == LiteralTypeSuffix.Int64 && mag == 9223372036854775808UL)
        {
            value = long.MinValue;
        }
        else if (mag > long.MaxValue)
        {
            value = unchecked((long)mag);
        }
        else
        {
            value = -(long)mag;
        }

        var neg = new LiteralExpr();
        neg.SetNegativeLiteral("-" + lit.RawText, value, lit.TypeSuffix, LiteralKind.Integer, lit.IntegerSuffixWidth);
        return neg;
    }

    private EidosAstNode ParsePrefix()
    {
        var startToken = ctx.Current;
        var text = ctx.GetText();

        // Prefix unary operators
        var prec = Precedence.TryGetPrefix(text);
        if (prec != null)
        {
            ctx.Advance(); // consume prefix op
            var operand = ParseExpr(prec.Value.Level);

            // Rust 风格：`-128i8` 允许有符号最小值（- 折叠为负字面量）
            if (text == "-" && FuseNegativeLiteral(operand) is { } fused)
            {
                fused.SetSpan(ctx.SpanFrom(startToken));
                return fused;
            }

            var unary = new UnaryExpr();
            unary.SetSpan(ctx.SpanFrom(startToken));
            unary.SetOperator(MapUnaryOp(text));
            unary.SetOperand(operand);
            return unary;
        }

        var primary = ParsePrimary();
        return ParsePostfix(primary);
    }

    private EidosAstNode ParsePostfix(EidosAstNode left)
    {
        while (true)
        {
            // Function call: expr(args)
            if (ctx.Check("("))
            {
                left = ParseCall(left);
                continue;
            }

            // Type-arg application: expr[Types]
            if (ctx.Check("[") && IsTypeArgLookahead())
            {
                left = ParseTypeArgAccess(left);
                continue;
            }

            // Index access: expr[index]
            if (ctx.Check("["))
            {
                left = ParseIndexAccess(left);
                continue;
            }

            // Short record update: expr.{ field: value }
            if (ctx.Check(".") && ctx.CheckPeek(1, "{"))
            {
                left = ParseRecordUpdate(left);
                continue;
            }

            // Field access / method call: expr.ident
            if (ctx.Check(".") && IsPostfixMemberName(left, ctx.Peek(1)))
            {
                if (ctx.IsNameFirstSyntax && TryParseAssociatedConstExpr(left, out var associatedConst))
                {
                    left = associatedConst;
                    continue;
                }

                left = ParseFieldAccess(left);
                continue;
            }

            // Infix backtick: left `func_name` right
            if (ctx.Check("`"))
            {
                left = ParseInfixBacktick(left);
                continue;
            }

            if (ctx.Check("with"))
            {
                ctx.Error(DiagnosticMessages.ParserWithClauseSyntaxRemoved);
                ctx.Advance();
                if (ctx.Check("handler"))
                {
                    _ = ParseRemovedHandlerExpression();
                }
                else if (ctx.Check("{"))
                {
                    SkipBalancedBlock();
                }
                else if (!ctx.IsEof)
                {
                    ctx.Advance();
                }
                continue;
            }

            if (ctx.IsNameFirstSyntax && ctx.Check("given"))
            {
                left = ParseGivenExpr(left);
                continue;
            }

            // Pattern lambda: CtorExpr => body  or  (pat1, pat2) => body
            if (_allowLambda && ctx.Check("=>") && IsPatternLike(left))
            {
                var lambdaStart = left.Span.Position >= 0 ? ctx.Peek(-1) : ctx.Current;
                ctx.Expect("=>");
                var body = ParseExpr();
                var lambda = new LambdaExpr();
                lambda.SetSpan(ctx.SpanFrom(lambdaStart));
                var paramPat = ExprToPattern(left);
                if (paramPat != null)
                    lambda.AddParameter(paramPat);
                lambda.SetBody(body);
                left = lambda;
                continue;
            }

            break;
        }

        return left;
    }

    private bool IsPostfixMemberName(EidosAstNode receiver, Token token) =>
        TokenKind.IsAnyIdentifier(token) ||
        receiver is IdentifierExpr { Name: WellKnownStrings.Meta.Module } &&
        string.Equals(ctx.GetText(token), WellKnownStrings.Keywords.Module, StringComparison.Ordinal);

    private bool TryParseAssociatedConstExpr(EidosAstNode left, out AssociatedConstExpr associatedConst)
    {
        associatedConst = null!;
        if (left is not PathExpr { IsTypePath: true } path)
        {
            return false;
        }

        var startToken = ctx.Current;
        ctx.Expect(".");
        var memberName = ctx.GetText();
        ctx.Advance();

        associatedConst = new AssociatedConstExpr();
        associatedConst.SetSpan(CreatePostfixSpan(left, startToken));
        associatedConst.SetTarget(CreateTypePathFromPathExpr(path));
        associatedConst.SetMemberName(memberName);
        return true;
    }

    private static TypePath CreateTypePathFromPathExpr(PathExpr path)
    {
        var typePath = new TypePath();
        typePath.SetPackageAlias(path.PackageAlias);
        typePath.ModulePath = [.. path.ModulePath];
        typePath.SetTypeName(path.Name);
        typePath.TypeArgs = [.. path.TypeArgs];
        typePath.SetSpan(path.Span);
        return typePath;
    }

    private GivenExpr ParseGivenExpr(EidosAstNode target)
    {
        var startToken = ctx.Current;
        ctx.Expect("given");
        var evidencePath = new List<string>();
        if (!TokenKind.IsAnyIdentifier(ctx.Current))
        {
            ctx.Error(DiagnosticMessages.ParserExpectedIdentifierAfterQualifiedSeparator);
        }
        else
        {
            evidencePath = QualifiedPathParser
                .ParseItemPath(
                    ctx,
                    TokenKind.IsAnyIdentifier,
                    DiagnosticMessages.ParserExpectedIdentifierAfterQualifiedSeparator)
                .ToPathParts();
        }

        var given = new GivenExpr();
        given.SetSpan(CreatePostfixSpan(target, startToken));
        given.SetTarget(target);
        given.SetEvidencePath(evidencePath);
        return given;
    }

    private IndexExpr ParseIndexAccess(EidosAstNode target)
    {
        var startToken = ctx.Current;
        ctx.Expect("[");

        EidosAstNode? index = null;
        if (ctx.Check("]"))
        {
            ctx.Error(DiagnosticMessages.ParserIndexExpressionRequiresIndex);
        }
        else
        {
            index = ParseExpr();
        }

        ctx.Expect("]");

        var indexExpr = new IndexExpr();
        indexExpr.SetSpan(CreatePostfixSpan(target, startToken));
        indexExpr.SetObject(target);
        if (index != null)
        {
            indexExpr.SetIndex(index);
        }
        else
        {
            indexExpr.MarkRecoveredMissingIndex();
        }

        return indexExpr;
    }

    private EidosAstNode ParsePrimary()
    {
        var startToken = ctx.Current;

        if (ctx.Check(WellKnownStrings.Keywords.Quote))
        {
            return ParseQuoteExpr();
        }

        if (ctx.Check("expand"))
        {
            return ParseExpandExpr();
        }

        if (ctx.Check("loop"))
        {
            return ParseLoopExpr();
        }

        if (ctx.Check("break"))
        {
            return ParseBreakExpr();
        }

        if (ctx.Check("continue"))
        {
            return ParseContinueExpr();
        }

        if (ctx.Check("return"))
        {
            return ParseReturnExpr();
        }

        if (ctx.Check(WellKnownStrings.Keywords.Unreachable))
        {
            ctx.Advance();
            var unreachable = new UnreachableExpr();
            unreachable.Span = ctx.SpanFrom(startToken);
            return unreachable;
        }

        // Integer / float literal
        if (TokenKind.IsNumber(ctx.Current))
        {
            var text = ctx.GetText();
            ctx.Advance();
            var lit = new LiteralExpr();
            lit.SetSpan(ctx.SpanFrom(startToken));
            lit.SetLiteral(text);
            return lit;
        }

        // String literal
        if (TokenKind.IsString(ctx.Current))
        {
            var text = ctx.GetText(); // 原始文本（含 r"/b" 前缀与外侧引号）
            ctx.Advance();
            var lit = new LiteralExpr();
            lit.SetSpan(ctx.SpanFrom(startToken));
            lit.SetLiteral(text);
            if (!lit.IsRecoveredError && lit.Kind == LiteralKind.ByteString)
            {
                return ExpandByteString(ctx, text, lit.Span);
            }

            return lit;
        }

        // Char literal
        if (TokenKind.IsChar(ctx.Current))
        {
            var text = ctx.GetText(); // 原始文本（含 b' 前缀与外侧引号）
            ctx.Advance();
            var lit = new LiteralExpr();
            lit.SetSpan(ctx.SpanFrom(startToken));
            lit.SetLiteral(text);
            return lit;
        }

        // Boolean literal
        if (ctx.Check("true") || ctx.Check("false"))
        {
            var text = ctx.GetText();
            ctx.Advance();
            var lit = new LiteralExpr();
            lit.SetSpan(ctx.SpanFrom(startToken));
            lit.SetLiteral(text);
            return lit;
        }

        // fn — lambda
        if (ctx.Check("fn"))
        {
            return ParseLambda();
        }

        // if expression
        if (ctx.Check("if"))
        {
            if (ctx.CheckPeek(1, "let"))
            {
                return ParseIfLetExpr();
            }

            return ParseIfExpr();
        }

        // decision table expression
        if (ctx.Check(WellKnownStrings.Keywords.Decide))
        {
            return ParseDecideExpr();
        }

        // while-let expression
        if (ctx.Check("while") && ctx.CheckPeek(1, "let"))
        {
            return ParseWhileLetExpr();
        }

        if (ctx.Check("handler"))
        {
            return ParseRemovedHandlerExpression();
        }

        if (ctx.Check("do"))
        {
            return ParseDoExpr();
        }

        // match expression
        if (ctx.Check("match"))
        {
            return ParseMatchExpr();
        }

        // parenthesized / tuple / unit
        if (ctx.Check("("))
        {
            return ParseParenExpr();
        }

        // Block expression: { stmt; stmt; expr }
        if (ctx.Check("{"))
        {
            return ParseBlock();
        }

        // list literal
        if (ctx.Check("["))
        {
            return ParseListExpr();
        }

        // Contextual record literal: .{ field: value }
        if (ctx.Check(".") && ctx.CheckPeek(1, "{"))
        {
            return ParseContextualRecordLiteral();
        }

        // Mutable anonymous lambda parameter: mut x => expr
        if (_allowLambda &&
            ctx.Check(WellKnownStrings.Keywords.Mut) &&
            TokenKind.IsIdentifier(ctx.Peek(1)) &&
            ctx.CheckPeek(2, "=>"))
        {
            return ParseMutableIdentLambda();
        }

        // All names enter through the same unresolved identifier/path syntax.
        // Symbol category is selected later by name lookup and type inference.
        if (TokenKind.IsAnyIdentifier(ctx.Current))
        {
            return ParseIdentOrLambda();
        }

        // Wildcard lambda: _ => expr
        if (_allowLambda && ctx.Check("_") && ctx.CheckPeek(1, "=>"))
        {
            ctx.Advance(); // consume "_"
            ctx.Expect("=>");
            var body = ParseExpr();
            var lambda = new LambdaExpr();
            lambda.SetSpan(ctx.SpanFrom(startToken));
            var paramPat = new VarPattern();
            paramPat.SetSpan(ctx.SpanFrom(startToken));
            paramPat.SetName("_");
            lambda.AddParameter(paramPat);
            lambda.SetBody(body);
            return lambda;
        }

        // Wildcard as expression
        if (ctx.Match("_"))
        {
            var ident = new IdentifierExpr();
            ident.SetSpan(ctx.SpanFrom(startToken));
            ident.SetName("_");
            return ident;
        }

        ctx.Error(DiagnosticMessages.ParserExpectedExpression(ctx.GetText()));
        ctx.Advance(); // error recovery: skip unexpected token
        var errorLit = new LiteralExpr();
        errorLit.SetSpan(new SourceSpan(startToken.Location, 0));
        errorLit.SetLiteral("0");
        errorLit.MarkRecoveredError(AstRecoveryReasons.ParserExpectedExpression);
        return errorLit;
    }

    private EidosAstNode ParseParenExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("(");

        if (TokenKind.IsOperatorIdentifier(ctx.Current) && ctx.CheckPeek(1, ")"))
        {
            var ident = new IdentifierExpr();
            ident.SetSpan(ctx.SpanFrom(startToken));
            ident.SetName(ctx.GetText());
            ctx.Advance();
            ctx.Expect(")");
            return ident;
        }

        // Unit: ()
        if (ctx.Match(")"))
        {
            var lit = new LiteralExpr();
            lit.SetSpan(ctx.SpanFrom(startToken));
            lit.SetLiteral("()");
            return lit;
        }

        var first = ParseExpr();

        // Tuple: (a, b, ...)
        if (ctx.Check(","))
        {
            var tuple = new TupleExpr();
            tuple.Elements = [first];
            while (ctx.Match(","))
                tuple.Elements.Add(ParseExpr());
            ctx.Expect(")");
            return tuple;
        }

        ctx.Expect(")");
        return first;
    }

    private EidosAstNode ParseListExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("[");

        if (ctx.Check("]"))
        {
            ctx.Advance();
            var list = new ListExpr();
            list.SetSpan(ctx.SpanFrom(startToken));
            return list;
        }

        // Seq comprehension: [expr | pat <- list, filter, ...]
        // 输出表达式的二元脊柱遇 `|` 即停（见 ParseExpr 的 stopAtBitBar），避免位或吞掉限定符分隔符。
        var first = ParseExpr(stopAtBitBar: true);

        if (ctx.Match("|"))
        {
            var comp = new ListComprehension();
            comp.Span = ctx.SpanFrom(startToken);
            comp.SetOutput(first);

            // Parse qualifiers
            comp.AddQualifier(ParseQualifier());
            while (ctx.Match(","))
            {
                if (ctx.Check("]")) break;
                comp.AddQualifier(ParseQualifier());
            }

            ctx.Expect("]");
            comp.Span = ctx.SpanFrom(startToken);
            return comp;
        }

        // Regular list: [a, b, c] or [head, ..tail]
        var regularList = new ListExpr();
        regularList.SetSpan(ctx.SpanFrom(startToken));
        regularList.AddElement(first);
        while (ctx.Match(","))
        {
            if (ctx.Check(".."))
            {
                ctx.Advance(); // consume ".."
                if (!ctx.Check("]"))
                {
                    regularList.AddElement(ParseExpr());
                }

                regularList.SetHasRest(true);
                break;
            }
            if (ctx.Check("]")) break;
            regularList.AddElement(ParseExpr());
        }

        ctx.Expect("]");
        regularList.SetSpan(ctx.SpanFrom(startToken));
        return regularList;
    }

    private Qualifier ParseQualifier()
    {
        var startToken = ctx.Current;

        if (!HasTopLevelGeneratorArrowBeforeQualifierBoundary())
        {
            var guardExpr = ParseExpr();
            var guard = new Qualifier();
            guard.Span = ctx.SpanFrom(startToken);
            guard.Kind = QualifierKind.Guard;
            guard.GuardExpression = guardExpr;
            return guard;
        }

        var pat = patternParser.ParsePattern();
        ctx.Expect("<-");

        var source = ParseExpr();
        var qual = new Qualifier();
        qual.Span = ctx.SpanFrom(startToken);
        qual.Kind = QualifierKind.Generator;
        qual.GeneratorPattern = pat;
        qual.GeneratorExpression = source;
        return qual;
    }

    private bool HasTopLevelGeneratorArrowBeforeQualifierBoundary()
    {
        var parenDepth = 0;
        var bracketDepth = 0;
        var braceDepth = 0;

        for (var offset = 0; ; offset++)
        {
            var token = ctx.Peek(offset);
            var text = ctx.GetText(token);

            if (text == "<eof>")
            {
                return false;
            }

            if (parenDepth == 0 && bracketDepth == 0 && braceDepth == 0)
            {
                if (text == "<-")
                {
                    return true;
                }

                if (text is "," or "]")
                {
                    return false;
                }
            }

            switch (text)
            {
                case "(":
                    parenDepth++;
                    break;
                case ")" when parenDepth > 0:
                    parenDepth--;
                    break;
                case "[":
                    bracketDepth++;
                    break;
                case "]" when bracketDepth > 0:
                    bracketDepth--;
                    break;
                case "{":
                    braceDepth++;
                    break;
                case "}" when braceDepth > 0:
                    braceDepth--;
                    break;
            }
        }
    }

    private PathExpr ParsePathExpr(Token startToken)
    {
        var parsedPath = QualifiedPathParser.ParseItemPath(
            ctx,
            TokenKind.IsAnyIdentifier,
            DiagnosticMessages.ParserExpectedIdentifierAfterQualifiedSeparator);

        var path = new PathExpr();
        path.SetSpan(ctx.SpanFrom(startToken));
        path.SetPackageAlias(parsedPath.PackageAlias);
        path.SetName(parsedPath.Name);
        path.SetModulePath(parsedPath.ModulePath);
        path.SetIsTypePath(false);

        // Optional type args: Path[Int, String]
        if (ctx.Check("[") && IsTypeArgLookahead())
        {
            var genericArguments = typeParser.TryParseGenericArguments();
            if (genericArguments != null)
                path.SetGenericArguments(genericArguments);
        }

        return path;
    }

    private EidosAstNode ParseCtorFromPath(PathExpr path, Token startToken)
    {
        var ctor = new CtorExpr();
        ctor.SetConstructorName(path.Name);
        var constructorPath = new TypePath();
        constructorPath.SetTypeName(path.Name);
        constructorPath.SetPackageAlias(path.PackageAlias);
        constructorPath.ModulePath = [..path.ModulePath];
        constructorPath.TypeArgs = [..path.TypeArgs];
        constructorPath.GenericArguments = [..path.GenericArguments];
        constructorPath.SetSpan(path.Span);
        ctor.SetConstructorPath(constructorPath);

        if (ctx.Match("("))
        {
            if (!ctx.Check(")"))
            {
                ctor.AddPositionalArg(ParseExpr());
                while (ctx.Match(","))
                    ctor.AddPositionalArg(ParseExpr());
            }
            ctx.Expect(")");
        }
        else if (ctx.Match("{"))
        {
            var firstField = true;
            while (!ctx.Check("}") && !ctx.IsEof)
            {
                if (ctx.Check(".."))
                {
                    if (!firstField || ctor.UpdateBase != null)
                    {
                        ctx.Error(DiagnosticMessages.ParserRecordUpdateSpreadPosition);
                    }

                    ParseCtorUpdateBase(ctor);
                }
                else
                {
                    ctor.AddNamedArg(ParseFieldInit());
                }

                firstField = false;
                if (!ctx.Match(","))
                {
                    break;
                }
            }
            ctx.Expect("}");
        }

        ctor.SetSpan(ctx.SpanFrom(startToken));
        return ctor;
    }

    private ContextualRecordLiteralExpr ParseContextualRecordLiteral()
    {
        var startToken = ctx.Current;
        ctx.Expect(".");
        ctx.Expect("{");

        var literal = new ContextualRecordLiteralExpr();

        if (!ctx.Check("}"))
        {
            literal.AddNamedArg(ParseFieldInit());
            while (ctx.Match(","))
            {
                if (ctx.Check("}"))
                {
                    break;
                }

                literal.AddNamedArg(ParseFieldInit());
            }
        }

        ctx.Expect("}");
        literal.SetSpan(ctx.SpanFrom(startToken));
        return literal;
    }

    private void ParseCtorUpdateBase(CtorExpr ctor)
    {
        ctx.Expect("..");
        ctor.SetUpdateBase(ParseExpr());
    }

    private RecordUpdateExpr ParseRecordUpdate(EidosAstNode baseExpression)
    {
        var startToken = ctx.Current;
        ctx.Expect(".");
        ctx.Expect("{");

        var update = new RecordUpdateExpr();
        update.SetBase(baseExpression);

        if (!ctx.Check("}"))
        {
            update.AddNamedArg(ParseFieldInit());
            while (ctx.Match(","))
            {
                if (ctx.Check("}"))
                {
                    break;
                }

                update.AddNamedArg(ParseFieldInit());
            }
        }

        ctx.Expect("}");
        update.SetSpan(CreatePostfixSpan(baseExpression, startToken));
        return update;
    }

    private FieldInit ParseFieldInit()
    {
        var fieldStart = ctx.Current;
        var fieldName = ctx.GetText();
        ctx.Advance();

        var field = new FieldInit();
        field.SetSpan(ctx.SpanFrom(fieldStart));
        field.SetFieldName(fieldName);

        if (ctx.Match(":"))
            field.SetValue(ParseExpr());
        else
            field.SetValue(new IdentifierExpr { Name = fieldName, IsConstructor = false });

        return field;
    }

    private EidosAstNode ParseIdentOrLambda()
    {
        var startToken = ctx.Current;

        // Anonymous lambda: x => expr
        if (_allowLambda && TokenKind.IsIdentifier(ctx.Current) && ctx.CheckPeek(1, "=>"))
        {
            var param = ctx.GetText();
            ctx.Advance(); // consume identifier
            ctx.Expect("=>");

            var body = ParseExpr();

            var lambda = new LambdaExpr();
            lambda.SetSpan(ctx.SpanFrom(startToken));
            var paramPat = new VarPattern();
            paramPat.SetSpan(ctx.SpanFrom(startToken));
            paramPat.SetName(param);
            lambda.AddParameter(paramPat);
            lambda.SetBody(body);
            return lambda;
        }

        // Namespace/member chain. Its category remains unresolved in the parser.
        if (QualifiedPathParser.IsQualifiedPathLookahead(ctx))
        {
            var path = ParsePathExpr(startToken);
            // A record body is syntactically constructor-only; parentheses remain
            // an ordinary CallExpr and are resolved by callable symbol identity.
            if (_allowRecordConstructor && ctx.Check("{"))
                return ParseCtorFromPath(path, startToken);
            return path;
        }

        // Simple identifier
        var name = ctx.GetText();
        ctx.Advance();
        if (_allowRecordConstructor && ctx.Check("{"))
        {
            var path = new PathExpr();
            path.SetSpan(ctx.SpanFrom(startToken));
            path.SetName(name);
            return ParseCtorFromPath(path, startToken);
        }

        var ident = new IdentifierExpr();
        ident.SetSpan(ctx.SpanFrom(startToken));
        ident.SetName(name);
        return ident;
    }

    private EidosAstNode ParseMutableIdentLambda()
    {
        var startToken = ctx.Current;
        ctx.Expect(WellKnownStrings.Keywords.Mut);
        var param = ctx.GetText();
        ctx.Advance();
        ctx.Expect("=>");

        var body = ParseExpr();

        var lambda = new LambdaExpr();
        lambda.SetSpan(ctx.SpanFrom(startToken));
        var paramPat = new VarPattern();
        paramPat.SetSpan(ctx.SpanFrom(startToken));
        paramPat.SetName(param);
        paramPat.SetMutableBinding(true);
        lambda.AddParameter(paramPat);
        lambda.SetBody(body);
        return lambda;
    }

    private LoopExpr ParseLoopExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("loop");
        var body = ParseBlock();

        var loop = new LoopExpr();
        loop.Span = ctx.SpanFrom(startToken);
        loop.SetBody(body);
        return loop;
    }

    private BreakExpr ParseBreakExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("break");

        EidosAstNode? value = null;
        if (!ctx.Check(";") && !ctx.Check("}") && !ctx.Check(")") && !ctx.Check("]") && !ctx.Check(",") && !ctx.IsEof)
        {
            value = ParseExpr();
        }

        var breakExpr = new BreakExpr();
        breakExpr.Span = ctx.SpanFrom(startToken);
        breakExpr.SetValue(value);
        return breakExpr;
    }

    private ContinueExpr ParseContinueExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("continue");

        var continueExpr = new ContinueExpr();
        continueExpr.Span = ctx.SpanFrom(startToken);
        return continueExpr;
    }

    private ReturnExpr ParseReturnExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("return");

        var returnExpr = new ReturnExpr();
        returnExpr.Span = ctx.SpanFrom(startToken);
        if (!IsExpressionTerminator())
        {
            returnExpr.SetValue(ParseExpr());
        }

        returnExpr.Span = ctx.SpanFrom(startToken);
        return returnExpr;
    }

    private bool IsExpressionTerminator()
    {
        return ctx.Check(";") ||
               ctx.Check("}") ||
               ctx.Check(")") ||
               ctx.Check("]") ||
               ctx.Check(",") ||
               ctx.IsEof;
    }

    private EidosAstNode ParseLambda()
    {
        var startToken = ctx.Current;
        ctx.Expect("fn");

        // 捕获子句（capture clauses as effects 提案）：fn own(a, p.b, q.{c, d}) ... / fn move(x) ...
        // own：整值名字在解析期脱糖为块内影子克隆 let；字段路径捕获克隆出的字段值并
        // 重写闭包体内的成员链。move：整值名是默认移动捕获的显式自文档（无代码差异）；
        // 字段路径则是部分移动（字段移出，属既有 partial-move 语义的显式化）。
        var ownNames = new List<string>();
        var ownPaths = new List<List<string>>();
        var movePaths = new List<List<string>>();
        var refNames = new List<string>();

        // ref 是关键字（ref/mref 前缀运算符），own/move 是上下文标识符。
        bool IsCaptureClauseStart()
        {
            if (ctx.Check("ref"))
            {
                return ctx.CheckPeek(1, "(");
            }

            return TokenKind.IsAnyIdentifier(ctx.Current) &&
                ctx.GetText() is "own" or "move" &&
                ctx.CheckPeek(1, "(");
        }

        while (IsCaptureClauseStart())
        {
            var mode = ctx.GetText();
            ctx.Advance();
            ctx.Expect("(");
            if (!ctx.Check(")"))
            {
                do
                {
                    if (!TokenKind.IsAnyIdentifier(ctx.Current))
                    {
                        ctx.Error(DiagnosticMessages.ParserUnexpectedToken(ctx.GetText()));
                        break;
                    }

                    var baseName = ctx.GetText();
                    ctx.Advance();
                    if (mode == "ref")
                    {
                        // ref(x)：整值借用捕获——名字列表，无字段路径形态。
                        refNames.Add(baseName);
                        goto clauseItemDone;
                    }

                    var segments = new List<string> { baseName };
                    if (ctx.Match("."))
                    {
                        if (ctx.Match("{"))
                        {
                            // 批量字段访问：p.{a, b, c}
                            do
                            {
                                if (!TokenKind.IsAnyIdentifier(ctx.Current))
                                {
                                    ctx.Error(DiagnosticMessages.ParserUnexpectedToken(ctx.GetText()));
                                    break;
                                }

                                var bulkPath = new List<string>(segments);
                                bulkPath.Add(ctx.GetText());
                                (mode == "own" ? ownPaths : movePaths).Add(bulkPath);
                                ctx.Advance();
                            }
                            while (ctx.Match(","));
                            ctx.Expect("}");
                        }
                        else
                        {
                            do
                            {
                                if (!TokenKind.IsAnyIdentifier(ctx.Current))
                                {
                                    ctx.Error(DiagnosticMessages.ParserUnexpectedToken(ctx.GetText()));
                                    break;
                                }

                                segments.Add(ctx.GetText());
                                ctx.Advance();
                            }
                            while (ctx.Match("."));

                            (mode == "own" ? ownPaths : movePaths).Add(segments);
                        }
                    }
                    else if (mode == "own")
                    {
                        ownNames.Add(baseName);
                    }

                clauseItemDone:;
                }
                while (ctx.Match(","));
            }

            ctx.Expect(")");
        }

        var lambda = new LambdaExpr();
        lambda.SetSpan(ctx.SpanFrom(startToken));

        // Parameters: (p1, p2) or single pattern
        if (ctx.Check("("))
        {
            ctx.Advance();
            if (!ctx.Check(")"))
            {
                lambda.AddParameter(patternParser.ParsePattern());
                while (ctx.Match(","))
                    lambda.AddParameter(patternParser.ParsePattern());
            }
            ctx.Expect(")");
        }
        else
        {
            lambda.AddParameter(patternParser.ParsePattern());
        }

        ctx.Match("=>");
        var body = ParseExpr();
        lambda.SetBody(body);
        lambda.SetSpan(ctx.SpanFrom(startToken));
        foreach (var refName in refNames)
        {
            lambda.AddRefCaptureName(refName);
        }

        var hasClauses = ownNames.Count > 0 || ownPaths.Count > 0 || movePaths.Count > 0;
        return hasClauses ? DesugarCaptureClauses(lambda, ownNames, ownPaths, movePaths, lambda.Span) : lambda;
    }

    /// <summary>
    /// 捕获子句脱糖。整值 own：<c>fn own(a) (x) => body</c> → 块
    /// <c>{ let a = &lt;clone_value&gt;(ref a); fn (x) => body }</c>——影子绑定使闭包
    /// 捕获克隆值，外层继续持有所有权。字段路径（own 与 move）：
    /// <c>fn own(p.heavy) ... / fn move(p.slot) ...</c> → 生成
    /// <c>let __cap_p_heavy = &lt;clone(ref p.heavy)&gt; / p.heavy</c>，并把闭包体内
    /// 匹配的成员链（MethodCallExpr 链）重写为该新名。仅对实际出现的路径生成绑定。
    /// </summary>
    private BlockExpr DesugarCaptureClauses(
        LambdaExpr lambda,
        List<string> ownNames,
        List<List<string>> ownPaths,
        List<List<string>> movePaths,
        Utils.SourceSpan span)
    {
        var freeVariables = new Eidosc.Mir.Closure.FreeVariableAnalyzer().Analyze(lambda);
        var block = new BlockExpr();
        block.SetSpan(span);
        foreach (var name in ownNames)
        {
            if (!freeVariables.Contains(name))
            {
                continue;
            }

            var identifier = new IdentifierExpr();
            identifier.SetName(name);
            identifier.SetSpan(span);

            var borrow = new UnaryExpr();
            borrow.SetOperator(UnaryOp.Ref);
            borrow.SetOperand(identifier);
            borrow.SetSpan(span);

            block.AddStatement(BuildCaptureLet(
                BuildPreludeCloneCall(borrow, span),
                name,
                span));
        }

        foreach (var (path, isOwn) in ownPaths.Select(static p => (p, true)).Concat(movePaths.Select(static p => (p, false))))
        {
            var freshName = "_cap_" + string.Join("_", path);
            var rewritten = RewriteMemberChainReferences(lambda.Body, path, freshName, span);
            if (rewritten == 0)
            {
                continue;
            }

            EidosAstNode value = BuildMemberPathExpression(path, span);
            if (isOwn)
            {
                var borrow = new UnaryExpr();
                borrow.SetOperator(UnaryOp.Ref);
                borrow.SetOperand(value);
                borrow.SetSpan(span);
                value = BuildPreludeCloneCall(borrow, span);
            }

            block.AddStatement(BuildCaptureLet(value, freshName, span));
        }

        // 与 ParseBlock 一致：尾表达式同时进 Statements 与 ResultExpression
        //（ResolveBlockReferences 只遍历 Statements）。
        block.AddStatement(lambda);
        block.SetResultExpression(lambda);
        return block;
    }

    private CallExpr BuildPreludeCloneCall(EidosAstNode borrowed, Utils.SourceSpan span)
    {
        var clonePath = new PathExpr();
        clonePath.SetSpan(span);
        clonePath.SetModulePath(["TraitInvoke"]);
        clonePath.SetName("clone_value");
        clonePath.IsPreludeInternalPath = true;

        var cloneCall = new CallExpr();
        cloneCall.SetSpan(span);
        cloneCall.SetFunction(clonePath);
        cloneCall.AddPositionalArg(borrowed);
        return cloneCall;
    }

    private static Eidosc.Ast.Declarations.LetDecl BuildCaptureLet(EidosAstNode value, string name, Utils.SourceSpan span)
    {
        var pattern = new Eidosc.Ast.Patterns.VarPattern();
        pattern.SetName(name);
        pattern.SetSpan(span);

        var let = new Eidosc.Ast.Declarations.LetDecl();
        let.SetSpan(span);
        let.SetPattern(pattern);
        let.SetMutable(false);
        let.SetValue(value);
        let.SetTypeAnnotation(null);
        let.SetAttributes([]);
        return let;
    }

    /// <summary>成员路径表达式（p.a.b → MethodCallExpr 链，基为 IdentifierExpr）。</summary>
    private static EidosAstNode BuildMemberPathExpression(List<string> path, Utils.SourceSpan span)
    {
        var baseIdentifier = new IdentifierExpr();
        baseIdentifier.SetName(path[0]);
        baseIdentifier.SetSpan(span);
        EidosAstNode current = baseIdentifier;
        for (var i = 1; i < path.Count; i++)
        {
            var access = new MethodCallExpr();
            access.SetSpan(span);
            access.SetReceiver(current);
            access.SetMethodName(path[i]);
            current = access;
        }

        return current;
    }

    /// <summary>
    /// 把闭包体内匹配 <c>path</c> 的成员链（MethodCallExpr 链根为基名 Identifier）
    /// 就地重写为 <c>freshName</c> 标识符，返回替换处数。经反射遍历 AST 子属性
    ///（含 Pattern 子树），匹配节点在父槽位替换。
    /// </summary>
    private static int RewriteMemberChainReferences(EidosAstNode? node, List<string> path, string freshName, Utils.SourceSpan span)
    {
        if (node == null)
        {
            return 0;
        }

        var replaced = 0;
        foreach (var property in node.GetType().GetProperties(ReflectionChildFlags))
        {
            if (property.GetIndexParameters().Length > 0)
            {
                continue;
            }

            var value = property.GetValue(node);
            switch (value)
            {
                case EidosAstNode child:
                    if (MatchesMemberChain(child, path))
                    {
                        property.SetValue(node, MakeFreshIdentifier(freshName, span));
                        replaced++;
                    }
                    else
                    {
                        replaced += RewriteMemberChainReferences(child, path, freshName, span);
                    }

                    break;
                case System.Collections.IList list:
                    for (var i = 0; i < list.Count; i++)
                    {
                        if (list[i] is EidosAstNode element)
                        {
                            if (MatchesMemberChain(element, path))
                            {
                                list[i] = MakeFreshIdentifier(freshName, span);
                                replaced++;
                            }
                            else
                            {
                                replaced += RewriteMemberChainReferences(element, path, freshName, span);
                            }
                        }
                    }

                    break;
            }
        }

        return replaced;
    }

    private static readonly System.Reflection.BindingFlags ReflectionChildFlags =
        System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance;

    private static IdentifierExpr MakeFreshIdentifier(string name, Utils.SourceSpan span)
    {
        var identifier = new IdentifierExpr();
        identifier.SetName(name);
        identifier.SetSpan(span);
        return identifier;
    }

    /// <summary>节点是否为 path 形状的成员链（MethodCallExpr 链，根为基名标识符）。</summary>
    private static bool MatchesMemberChain(EidosAstNode? node, List<string> path)
    {
        if (node is not MethodCallExpr methodCall || path.Count < 2)
        {
            return false;
        }

        var current = (EidosAstNode?)methodCall;
        for (var i = path.Count - 1; i >= 1; i--)
        {
            if (current is not MethodCallExpr link || link.MethodName != path[i])
            {
                return false;
            }

            current = link.Receiver;
        }

        return current is IdentifierExpr { Name: var baseName } && baseName == path[0];
    }

    private EidosAstNode ParseIfLetExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("if");
        ctx.Expect("let");

        var pattern = patternParser.ParsePattern();
        ctx.Expect("=");
        var matched = ParseExpr(Precedence.Selection + 1, allowLambda: false);
        ctx.Expect("then");

        var ifLet = new IfLetExpr();
        ifLet.SetPattern(pattern);
        ifLet.SetMatchedExpression(matched);
        ifLet.SetThenBranch(ParseBlockOrExpr(Precedence.Selection + 1));

        if (ctx.Match("else"))
        {
            ifLet.SetElseBranch(ParseBlockOrExpr());
        }

        ifLet.SetSpanValue(ctx.SpanFrom(startToken));
        return ifLet;
    }

    private EidosAstNode ParseWhileLetExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("while");
        ctx.Expect("let");

        var pattern = patternParser.ParsePattern();
        ctx.Expect("=");
        var matched = ParseExpr(Precedence.Selection + 1, allowLambda: false);
        ctx.Expect("then");

        var whileLet = new WhileLetExpr();
        whileLet.SetPattern(pattern);
        whileLet.SetMatchedExpression(matched);
        whileLet.SetBody(ParseBlockOrExpr());
        whileLet.SetSpanValue(ctx.SpanFrom(startToken));
        return whileLet;
    }

    private EidosAstNode ParseRemovedHandlerExpression()
    {
        var startToken = ctx.Current;
        ctx.Error(DiagnosticMessages.ParserHandlerSyntaxRemoved);
        ctx.Advance();
        while (!ctx.IsEof && !ctx.Check("{") && !ctx.Check(";") && !ctx.Check("}"))
        {
            ctx.Advance();
        }
        SkipBalancedBlock();

        var recovered = new IdentifierExpr();
        recovered.SetSpan(ctx.SpanFrom(startToken));
        recovered.SetName("handler");
        return recovered;
    }

    private void SkipBalancedBlock()
    {
        if (!ctx.Match("{"))
        {
            return;
        }

        var depth = 1;
        while (!ctx.IsEof && depth > 0)
        {
            if (ctx.Match("{")) depth++;
            else if (ctx.Match("}")) depth--;
            else ctx.Advance();
        }
    }

    private DoExpr ParseDoExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("do");
        ctx.Expect("{", DiagnosticMessages.ParserExpectedLeftBraceAfterDo);

        var doExpr = new DoExpr();
        while (!ctx.Check("}") && !ctx.IsEof)
        {
            var pos = ctx.Position;
            doExpr.Bindings.Add(ParseDoBinding());
            ctx.Match(";");

            if (ctx.Position == pos)
            {
                ctx.Advance();
            }
        }

        ctx.Expect("}", DiagnosticMessages.ParserExpectedRightBraceAfterDoExpression);
        doExpr.Span = ctx.SpanFrom(startToken);
        return doExpr;
    }

    private DoBinding ParseDoBinding()
    {
        if (ctx.IsNameFirstSyntax &&
            TokenKind.IsIdentifier(ctx.Current) &&
            string.Equals(ctx.GetText(ctx.Peek(1)), ":=", StringComparison.Ordinal))
        {
            var name = ctx.GetText();
            ctx.Advance();
            ctx.Expect(":=");
            return DoBinding.CreateLet(name, ParseExpr());
        }

        if (ctx.Match("let"))
        {
            var name = ctx.GetText();
            ctx.Advance();
            ctx.Expect("=", DiagnosticMessages.ParserExpectedEqualInDoLetBinding);
            return DoBinding.CreateLet(name, ParseExpr());
        }

        if (HasTopLevelLeftArrowBeforeDoItemEnd())
        {
            var pattern = patternParser.ParsePattern();
            ctx.Expect("<-", DiagnosticMessages.ParserExpectedLeftArrowInDoBinding);
            return DoBinding.CreateBind(pattern, ParseExpr());
        }

        return DoBinding.CreateExpr(ParseExpr());
    }

    private bool HasTopLevelLeftArrowBeforeDoItemEnd()
    {
        var depth = 0;
        for (var offset = 0; ctx.Peek(offset) is not EofToken; offset++)
        {
            var text = ctx.GetText(ctx.Peek(offset));
            switch (text)
            {
                case "(" or "[" or "{":
                    depth++;
                    break;
                case ")" or "]":
                    depth--;
                    break;
                case "}":
                    if (depth == 0)
                    {
                        return false;
                    }
                    depth--;
                    break;
                case ";" when depth == 0:
                    return false;
                case "<-" when depth == 0:
                    return true;
            }
        }

        return false;
    }

    private string ParseQualifiedName()
    {
        var parts = QualifiedPathParser.Parse(
            ctx,
            TokenKind.IsAnyIdentifier,
            DiagnosticMessages.ParserExpectedIdentifierAfterQualifiedSeparator);
        if (parts.Count <= 1)
        {
            return parts.Count == 0 ? string.Empty : parts[0];
        }

        if (ctx.IsNameFirstSyntax)
        {
            return string.Join(WellKnownStrings.Separators.Path, parts);
        }

        return string.Join(WellKnownStrings.Separators.ModulePath, parts.Take(parts.Count - 1)) +
               WellKnownStrings.Separators.Path +
               parts[^1];
    }

    private EidosAstNode ParseIfExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("if");

        var ifExpr = new IfExpr();
        ifExpr.SetSpan(ctx.SpanFrom(startToken));

        // Condition expression
        var condition = ParseExpr(Precedence.Selection + 1);
        ifExpr.SetCondition(condition);

        // then block
        ctx.Expect("then");
        var thenBranch = ParseBlockOrExpr(Precedence.Selection + 1);
        ifExpr.SetThenBranch(thenBranch);

        // Optional else
        if (ctx.Match("else"))
        {
            var elseBranch = ParseBlockOrExpr();
            ifExpr.SetElseBranch(elseBranch);
        }

        ifExpr.SetSpan(ctx.SpanFrom(startToken));
        return ifExpr;
    }

    private EidosAstNode ParseMatchExpr()
    {
        var startToken = ctx.Current;
        ctx.Expect("match");

        var matchExpr = new MatchExpr();
        matchExpr.SetSpan(ctx.SpanFrom(startToken));

        var matched = ParseMatchScrutinee();
        matchExpr.SetMatchedExpression(matched);

        ctx.Expect("{");

        while (!ctx.Check("}") && !ctx.IsEof)
        {
            var pos = ctx.Position;
            var branch = ParsePatternBranch();
            matchExpr.AddBranch(branch);
            ctx.Match(","); // optional trailing comma
            if (ctx.Position == pos) { ctx.Advance(); }
        }

        ctx.Expect("}");
        matchExpr.SetSpan(ctx.SpanFrom(startToken));
        return matchExpr;
    }

    private EidosAstNode ParseMatchScrutinee()
    {
        var previousRecordConstructorMode = _allowRecordConstructor;
        _allowRecordConstructor = false;
        try
        {
            return ParseExpr();
        }
        finally
        {
            _allowRecordConstructor = previousRecordConstructorMode;
        }
    }

    private ExpandExpr ParseExpandExpr()
    {
        var start = ctx.Expect("expand");
        var invocation = new MetaInvocationSyntax();
        var path = new List<string>();
        if (!TokenKind.IsAnyIdentifier(ctx.Current))
        {
            ctx.Error("expression expand requires a meta generator path");
        }
        else
        {
            path.Add(ctx.GetText());
            ctx.Advance();
            while (ctx.Match("."))
            {
                if (!TokenKind.IsAnyIdentifier(ctx.Current))
                {
                    ctx.Error("expected a generator name after '.'");
                    break;
                }

                path.Add(ctx.GetText());
                ctx.Advance();
            }
        }

        invocation.SetGeneratorPath(path);
        if (ctx.Match("("))
        {
            if (!ctx.Check(")"))
            {
                invocation.AddExplicitArgument(ParseExpr());
                while (ctx.Match(","))
                {
                    invocation.AddExplicitArgument(ParseExpr());
                }
            }

            ctx.Expect(")");
        }

        invocation.SetSpan(ctx.SpanFrom(start));
        var expansion = new ExpandExpr();
        expansion.SetInvocation(invocation);
        expansion.SetSpan(ctx.SpanFrom(start));
        return expansion;
    }

    internal PatternBranch ParsePatternBranch()
    {
        var startToken = ctx.Current;
        var branch = new PatternBranch();
        branch.SetSpan(ctx.SpanFrom(startToken));

        // Curried pattern: p1 p2 ... => body
        var patterns = new List<Pattern>();
        patterns.Add(patternParser.ParsePattern());

        var guards = new List<EidosAstNode>();
        while (!ctx.Check("=>") && !ctx.IsEof)
        {
            if (ctx.Check("when"))
            {
                ctx.Advance();
                guards.Add(ParseGuardExpression());
                continue;
            }
            var pos = ctx.Position;
            patterns.Add(patternParser.ParsePattern());
            if (ctx.Position == pos) { ctx.Advance(); break; }
        }

        ctx.Expect("=>");
        var body = ParseExpr();
        branch.SetBody(body);

        branch.SetPatterns(patterns);
        var guard = CombineGuards(guards);
        if (guard != null) branch.SetGuard(guard);
        branch.SetSpan(ctx.SpanFrom(startToken));
        return branch;
    }

    private EidosAstNode ParseGuardExpression()
    {
        if (!GuardExpressionLookahead.HasTopLevelPatternGuardSource(ctx))
        {
            return ParseExprNoLambda();
        }

        var startToken = ctx.Current;
        var pattern = patternParser.ParsePattern();
        if (ctx.Match("<-"))
        {
            var guard = new PatternGuardExpr();
            guard.SetSpanValue(ctx.SpanFrom(startToken));
            guard.SetPattern(pattern);
            if (!IsPatternGuardSourceBoundary())
            {
                var source = ParseExprNoLambda();
                guard.SetSourceExpression(source);
            }
            return guard;
        }

        return ParseExprNoLambda();
    }

    private bool IsPatternGuardSourceBoundary()
    {
        if (ctx.IsEof)
        {
            return true;
        }

        return ctx.GetRawText() is "=>" or "when" or "," or "}" or ")" or "]";
    }

    private static EidosAstNode? CombineGuards(IReadOnlyList<EidosAstNode> guards)
    {
        if (guards.Count == 0)
        {
            return null;
        }

        if (guards.Count == 1)
        {
            return guards[0];
        }

        var sequential = new SequentialGuardExpr();
        sequential.SetSpanValue(new SourceSpan(guards[0].Span.Location, guards[^1].Span.EndPosition - guards[0].Span.Position));
        foreach (var guard in guards)
        {
            sequential.AddGuard(guard);
        }

        return sequential;
    }

    private EidosAstNode ParseCall(EidosAstNode function)
    {
        var startToken = ctx.Current;
        var callStart = function.Span.Position >= 0 ? function.Span.Location : startToken.Location;
        ctx.Expect("(");

        var call = new CallExpr();
        call.SetSpan(new SourceSpan(callStart, startToken.Location.Position + startToken.Length - callStart.Position));
        call.SetFunction(function);

        if (!ctx.Check(")"))
        {
            // Named arg: name = expr
            if (IsNamedArgLookahead())
            {
                ParseNamedArg(call);
            }
            else
            {
                call.AddPositionalArg(ParseExpr());
            }

            while (ctx.Match(","))
            {
                if (IsNamedArgLookahead())
                    ParseNamedArg(call);
                else
                    call.AddPositionalArg(ParseExpr());
            }
        }

        ctx.Expect(")");
        var endToken = ctx.Peek(-1);
        call.SetSpan(new SourceSpan(callStart, endToken.Location.Position + endToken.Length - callStart.Position));
        return call;
    }

    private void ParseNamedArg(CallExpr call)
    {
        var name = ctx.GetText();
        ctx.Advance();
        ctx.Expect("=");
        var value = ParseExpr();
        call.AddNamedArg(new NamedArg { Name = name, Value = value });
    }

    private bool IsNamedArgLookahead()
    {
        return TokenKind.IsIdentifier(ctx.Current) && ctx.CheckPeek(1, "=");
    }

    private EidosAstNode ParseFieldAccess(EidosAstNode left)
    {
        var startToken = ctx.Current;
        ctx.Expect(".");
        var memberNameToken = ctx.Current;
        var fieldName = ctx.GetText();
        ctx.Advance();

        var methodCall = new MethodCallExpr();
        methodCall.SetSpan(CreatePostfixSpan(left, startToken));
        methodCall.SetReceiver(left);
        methodCall.SetMethodName(fieldName);
        methodCall.SetMemberNameSpan(new SourceSpan(memberNameToken.Location, memberNameToken.Length));

        if (ctx.Match("("))
        {
            methodCall.MarkExplicitCallSyntax();
            ParseMethodCallArgs(methodCall);
            ctx.Expect(")");
            methodCall.SetSpan(CreatePostfixSpan(left, startToken));
        }

        return methodCall;
    }

    private void ParseMethodCallArgs(MethodCallExpr methodCall)
    {
        if (ctx.Check(")"))
        {
            return;
        }

        if (IsNamedArgLookahead())
        {
            ParseNamedArg(methodCall);
        }
        else
        {
            methodCall.AddPositionalArg(ParseExpr());
        }

        while (ctx.Match(","))
        {
            if (ctx.Check(")"))
            {
                break;
            }

            if (IsNamedArgLookahead())
                ParseNamedArg(methodCall);
            else
                methodCall.AddPositionalArg(ParseExpr());
        }
    }

    private void ParseNamedArg(MethodCallExpr methodCall)
    {
        var name = ctx.GetText();
        ctx.Advance();
        ctx.Expect("=");
        var value = ParseExpr();
        methodCall.AddNamedArg(new NamedArg { Name = name, Value = value });
    }

    private EidosAstNode ParseTypeArgAccess(EidosAstNode left)
    {
        var startToken = ctx.Current;
        var genericArguments = typeParser.TryParseGenericArguments();
        if (genericArguments == null)
            return left;

        if (left is PathExpr pathExpr)
        {
            pathExpr.SetGenericArguments(genericArguments);
            pathExpr.SetSpan(CreatePostfixSpan(left, startToken));
            return pathExpr;
        }

        var typeApplication = new IndexExpr();
        typeApplication.SetSpan(CreatePostfixSpan(left, startToken));
        typeApplication.SetObject(left);
        typeApplication.SetGenericArguments(genericArguments);
        return typeApplication;
    }

    private EidosAstNode ParseInfixBacktick(EidosAstNode left)
    {
        var startToken = ctx.Current;
        ctx.Expect("`");
        var funcName = ctx.GetText();
        ctx.Advance();
        ctx.Expect("`");

        var right = ParseExpr(Precedence.Additive);

        var infixCall = new InfixCallExpr();
        infixCall.SetSpan(CreatePostfixSpan(left, startToken));
        infixCall.SetLeft(left);
        infixCall.SetFunctionName(funcName);
        infixCall.SetRight(right);
        return infixCall;
    }

    private SourceSpan CreatePostfixSpan(EidosAstNode left, Token fallbackStart)
    {
        var start = left.Span.Position >= 0 ? left.Span.Location : fallbackStart.Location;
        var end = ctx.Peek(-1);
        return new SourceSpan(start, end.Location.Position + end.Length - start.Position);
    }

    private EidosAstNode ParseBlockOrExpr(int minPrec = 0)
    {
        if (ctx.Check("{"))
        {
            return ParseBlock();
        }
        return ParseExpr(minPrec);
    }

    private BlockExpr ParseBlock()
    {
        var startToken = ctx.Current;
        ctx.Expect("{");

        var block = new BlockExpr();
        block.SetSpan(ctx.SpanFrom(startToken));
        EidosAstNode? lastItem = null;
        var lastItemHadSemicolon = false;
        PushMutableBindingScope();

        try
        {
            while (!ctx.Check("}") && !ctx.IsEof)
            {
                var pos = ctx.Position;
                EidosAstNode stmt;

                var text = ctx.GetText();
                if (text == "let")
                    stmt = ParseBlockStatement(text);
                else if (ctx.IsNameFirstSyntax && IsPlaceAssignmentStart())
                    stmt = ParseNameFirstAssignment();
                else if (ctx.IsNameFirstSyntax && IsKnownMutableLocalAssignmentStart())
                    stmt = ParseNameFirstAssignment();
                else if (ctx.IsNameFirstSyntax && IsKnownModuleLevelMutableAssignmentStart())
                    stmt = ParseNameFirstAssignment();
                else if (ctx.IsNameFirstSyntax && IsNameFirstLocalBindingStart())
                    stmt = ParseNameFirstLocalBinding();
                else if (ctx.IsNameFirstSyntax && IsNameFirstAssignmentStart())
                    stmt = ParseNameFirstAssignment();
                else if (_allowLambda && HasBinderListLambdaBeforeBlockItemEnd())
                    stmt = ParseBinderListLambda();
                else
                    stmt = ParseExpr();

                RegisterMutableBinding(stmt);

                var hasSemicolon = ctx.Match(";");
                if (hasSemicolon && stmt is ExpandExpr expansion)
                {
                    var statementExpansion = new ExpandStmt();
                    statementExpansion.SetInvocation(expansion.Invocation);
                    statementExpansion.SetSpan(expansion.Span);
                    stmt = statementExpansion;
                }
                block.AddStatement(stmt);
                lastItem = stmt;
                lastItemHadSemicolon = hasSemicolon;
                if (ctx.Position == pos) { ctx.Advance(); }
            }
        }
        finally
        {
            _mutableBlockBindings.Pop();
        }

        if (lastItem != null && !lastItemHadSemicolon && IsBlockResultExpression(lastItem))
        {
            block.SetResultExpression(lastItem);
        }
        ctx.Expect("}");
        block.SetSpan(ctx.SpanFrom(startToken));
        return block;
    }

    private LambdaExpr ParseBinderListLambda()
    {
        var startToken = ctx.Current;
        var lambda = new LambdaExpr();
        lambda.AddParameter(patternParser.ParsePattern());

        while (ctx.Match(","))
        {
            if (ctx.Check("=>") || ctx.Check("}") || ctx.IsEof)
            {
                ctx.Error(DiagnosticMessages.ParserExpectedPattern(ctx.GetText()));
                break;
            }

            lambda.AddParameter(patternParser.ParsePattern());
        }

        ctx.Expect("=>");
        lambda.SetBody(ParseExpr());
        lambda.SetSpan(ctx.SpanFrom(startToken));
        return lambda;
    }

    private bool HasBinderListLambdaBeforeBlockItemEnd()
    {
        var parenDepth = 0;
        var bracketDepth = 0;
        var braceDepth = 0;
        var hasTopLevelComma = false;

        for (var offset = 0; ctx.Peek(offset) is not EofToken; offset++)
        {
            var text = ctx.GetText(ctx.Peek(offset));
            if (parenDepth == 0 && bracketDepth == 0 && braceDepth == 0)
            {
                if (text == ",")
                {
                    hasTopLevelComma = true;
                    continue;
                }

                if (text == "=>")
                {
                    return hasTopLevelComma;
                }

                if (text is ";" or "}")
                {
                    return false;
                }
            }

            switch (text)
            {
                case "(":
                    parenDepth++;
                    break;
                case ")":
                    parenDepth = Math.Max(0, parenDepth - 1);
                    break;
                case "[":
                    bracketDepth++;
                    break;
                case "]":
                    bracketDepth = Math.Max(0, bracketDepth - 1);
                    break;
                case "{":
                    braceDepth++;
                    break;
                case "}":
                    braceDepth = Math.Max(0, braceDepth - 1);
                    break;
            }
        }

        return false;
    }

    internal BlockExpr ParseFunctionBlock() => ParseBlock();

    private void PushMutableBindingScope()
    {
        _mutableBlockBindings.Push(_mutableBlockBindings.Count == 0
            ? new HashSet<string>(StringComparer.Ordinal)
            : new HashSet<string>(_mutableBlockBindings.Peek(), StringComparer.Ordinal));
    }

    private void RegisterMutableBinding(EidosAstNode stmt)
    {
        if (_mutableBlockBindings.Count == 0 ||
            stmt is not LetDecl { IsMutable: true, Pattern: VarPattern pattern } ||
            string.IsNullOrWhiteSpace(pattern.Name) ||
            pattern.Name == "_")
        {
            return;
        }

        _mutableBlockBindings.Peek().Add(pattern.Name);
    }

    private static bool IsBlockResultExpression(EidosAstNode node)
    {
        return node is Expression;
    }

    private EidosAstNode ParseBlockStatement(string keyword)
    {
        var startToken = ctx.Current;
        ctx.Advance(); // consume let

        if (keyword == "let")
        {
            if (ctx.Match("?"))
            {
                var questionPattern = patternParser.ParsePattern();
                ctx.Expect("=");
                var questionInitValue = ParseExpr();
                var questionDecl = new LetQuestionDecl();
                questionDecl.SetSpan(ctx.SpanFrom(startToken));
                questionDecl.SetPattern(questionPattern);
                questionDecl.SetValue(questionInitValue);
                questionDecl.SetAttributes([]);
                return questionDecl;
            }

            var isMutable = ctx.Match(WellKnownStrings.Keywords.Mut);
            var pattern = patternParser.ParsePattern();
            TypeNode? typeAnnotation = null;
            if (ctx.Match(":"))
            {
                typeAnnotation = typeParser.ParseType();
            }

            var initValue = ParseInitializerOrRecovery(startToken);
            var decl = new LetDecl();
            decl.SetSpan(ctx.SpanFrom(startToken));
            decl.SetMutable(isMutable);
            decl.SetPattern(pattern);
            decl.SetTypeAnnotation(typeAnnotation);
            decl.SetValue(initValue);
            decl.SetAttributes([]);
            return decl;
        }

        ctx.Error(DiagnosticMessages.ParserUnexpectedToken(keyword));
        return CreateRecoveredLiteral(startToken);
    }

    private LetDecl ParseNameFirstLocalBinding()
    {
        var startToken = ctx.Current;
        var isComptime = ctx.Match(WellKnownStrings.Keywords.Comptime);
        var isMutable = ctx.Match(WellKnownStrings.Keywords.Mut);
        var pattern = patternParser.ParsePattern();
        TypeNode? typeAnnotation = null;
        if (ctx.Match(":"))
        {
            typeAnnotation = typeParser.ParseType();
        }

        ctx.Expect(":=");
        var initValue = ParseExpr();
        var decl = new LetDecl();
        decl.SetSpan(ctx.SpanFrom(startToken));
        decl.SetComptime(isComptime);
        decl.SetMutable(isMutable);
        decl.SetPattern(pattern);
        decl.SetTypeAnnotation(typeAnnotation);
        decl.SetValue(initValue);
        decl.SetAttributes([]);
        return decl;
    }

    private Assignment ParseNameFirstAssignment()
    {
        var startToken = ctx.Current;
        var target = ParsePrefix();
        if (!ctx.Match(":="))
        {
            ctx.Expect("=");
        }
        var value = ParseExpr();
        var assignment = new Assignment();
        assignment.SetSpan(ctx.SpanFrom(startToken));
        assignment.SetTargetExpression(target);
        assignment.SetValue(value);
        return assignment;
    }

    private bool IsNameFirstLocalBindingStart()
    {
        if (ctx.Check(WellKnownStrings.Keywords.Comptime))
        {
            return true;
        }

        if (ctx.Check(WellKnownStrings.Keywords.Mut))
        {
            return true;
        }

        if (ctx.Check("ref") || ctx.Check("mref"))
        {
            return TokenKind.IsIdentifier(ctx.Peek(1)) &&
                   string.Equals(ctx.GetText(ctx.Peek(2)), ":=", StringComparison.Ordinal);
        }

        if (ctx.Check("(") || ctx.Check("[") || ctx.Check("_"))
        {
            return TryFindPatternBindingOperator(out _);
        }

        if (!TokenKind.IsIdentifier(ctx.Current))
        {
            return false;
        }

        if (ctx.CheckPeek(1, ":="))
        {
            return true;
        }

        return ctx.CheckPeek(1, ":") && TryFindPatternBindingOperator(out _);
    }

    private bool IsNameFirstAssignmentStart()
    {
        return TryFindImmediatePlaceAssignmentOperator(out _, out _);
    }

    private bool IsPlaceAssignmentStart()
    {
        return TryFindImmediatePlaceAssignmentOperator(out var assignmentOperator, out var isComplexPlace) &&
               isComplexPlace &&
               assignmentOperator == ":=";
    }

    private bool IsKnownMutableLocalAssignmentStart()
    {
        return _mutableBlockBindings.Count > 0 &&
               TokenKind.IsIdentifier(ctx.Current) &&
               _mutableBlockBindings.Peek().Contains(ctx.GetText()) &&
               ctx.CheckPeek(1, ":=");
    }

    private bool IsKnownModuleLevelMutableAssignmentStart()
    {
        return TokenKind.IsIdentifier(ctx.Current) &&
               ctx.IsKnownModuleLevelMutableBinding(ctx.Current) &&
               ctx.CheckPeek(1, ":=");
    }

    private bool TryFindImmediatePlaceAssignmentOperator(
        out string assignmentOperator,
        out bool isComplexPlace)
    {
        assignmentOperator = string.Empty;
        isComplexPlace = false;
        var offset = 0;

        while (string.Equals(ctx.GetText(ctx.Peek(offset)), "*", StringComparison.Ordinal))
        {
            isComplexPlace = true;
            offset++;
        }

        // 括号包裹的解引用头（(*p).x = v / (*p).x[i] = v）：跳过括号对后
        // 继续按标识符位扫描——显式解引用的成员写是借用写（MRef 臂的通道）。
        var parenthesizedDeref = false;
        if (string.Equals(ctx.GetText(ctx.Peek(offset)), "(", StringComparison.Ordinal) &&
            string.Equals(ctx.GetText(ctx.Peek(offset + 1)), "*", StringComparison.Ordinal) &&
            TokenKind.IsAnyIdentifier(ctx.Peek(offset + 2)) &&
            string.Equals(ctx.GetText(ctx.Peek(offset + 3)), ")", StringComparison.Ordinal))
        {
            isComplexPlace = true;
            parenthesizedDeref = true;
            offset += 4;
        }

        if (!parenthesizedDeref)
        {
            if (!TokenKind.IsAnyIdentifier(ctx.Peek(offset)))
            {
                return false;
            }

            offset++;
        }
        while (offset < 256)
        {
            var text = ctx.GetText(ctx.Peek(offset));
            if (text == ".")
            {
                if (!TokenKind.IsAnyIdentifier(ctx.Peek(offset + 1)))
                {
                    return false;
                }

                isComplexPlace = true;
                offset += 2;
                continue;
            }

            if (text == "[")
            {
                isComplexPlace = true;
                if (!TrySkipBalancedTokenRange(ref offset, "[", "]"))
                {
                    return false;
                }

                continue;
            }

            if (text is ":=" or "=")
            {
                assignmentOperator = text;
                return true;
            }

            return false;
        }

        return false;
    }

    private bool TryFindPatternBindingOperator(out int operatorOffset)
    {
        operatorOffset = -1;
        var offset = 0;
        var parenDepth = 0;
        var bracketDepth = 0;
        var braceDepth = 0;

        while (offset < 256)
        {
            var token = ctx.Peek(offset);
            if (token is EofToken)
            {
                return false;
            }

            var text = ctx.GetText(token);
            if (parenDepth == 0 && bracketDepth == 0 && braceDepth == 0)
            {
                if (text == ":=")
                {
                    operatorOffset = offset;
                    return true;
                }

                if (offset > 0 && text is ";" or "}" or "=>" or "=")
                {
                    return false;
                }
            }

            switch (text)
            {
                case "(":
                    parenDepth++;
                    break;
                case ")":
                    if (parenDepth == 0)
                    {
                        return false;
                    }

                    parenDepth--;
                    break;
                case "[":
                    bracketDepth++;
                    break;
                case "]":
                    if (bracketDepth == 0)
                    {
                        return false;
                    }

                    bracketDepth--;
                    break;
                case "{":
                    braceDepth++;
                    break;
                case "}":
                    if (braceDepth == 0)
                    {
                        return false;
                    }

                    braceDepth--;
                    break;
            }

            offset++;
        }

        return false;
    }

    private bool TrySkipBalancedTokenRange(ref int offset, string open, string close)
    {
        if (!string.Equals(ctx.GetText(ctx.Peek(offset)), open, StringComparison.Ordinal))
        {
            return false;
        }

        var depth = 0;
        while (offset < 256)
        {
            var token = ctx.Peek(offset);
            if (token is EofToken)
            {
                return false;
            }

            var text = ctx.GetText(token);
            if (text == open)
            {
                depth++;
            }
            else if (text == close)
            {
                depth--;
                offset++;
                if (depth == 0)
                {
                    return true;
                }
            }

            offset++;
        }

        return false;
    }

    private bool HasTopLevelTokenBeforeTerminator(string expected)
    {
        var depth = 0;
        for (var offset = 0; offset < 64; offset++)
        {
            var token = ctx.Peek(offset);
            if (token is EofToken)
            {
                return false;
            }

            var text = ctx.GetText(token);
            if (depth == 0)
            {
                if (text == expected)
                {
                    if (expected == "=" &&
                        (ctx.CheckPeek(offset + 1, "=") ||
                         (offset > 0 && ctx.CheckPeek(offset - 1, "="))))
                    {
                        continue;
                    }

                    return true;
                }

                if (text is ";" or "}" or "=>" or ",")
                {
                    return false;
                }
            }

            depth += text switch
            {
                "(" or "[" or "{" => 1,
                ")" or "]" or "}" => -1,
                _ => 0
            };
            depth = Math.Max(0, depth);
        }

        return false;
    }

    private EidosAstNode ParseInitializerOrRecovery(Token startToken)
    {
        if (ctx.Match("="))
        {
            return ParseExpr();
        }

        ctx.Error(DiagnosticMessages.ParserExpectedToken("="));
        return CreateRecoveredLiteral(startToken);
    }

    private static LiteralExpr CreateRecoveredLiteral(Token token)
    {
        var literal = new LiteralExpr();
        literal.SetSpan(new SourceSpan(token.Location, 0));
        literal.SetLiteral("0");
        literal.MarkRecoveredError(AstRecoveryReasons.ParserMissingInitializer);
        return literal;
    }

    private bool IsTypeArgLookahead()
    {
        if (!ctx.Check("["))
        {
            return false;
        }

        // A single expression-shaped argument is deliberately left as IndexExpr.
        // Name resolution reinterprets it as a generic application only when the
        // receiver symbol actually declares a matching generic parameter. This
        // keeps values[index] independent from identifier spelling.
        return HasTopLevelGenericArgumentSeparator() || HasTypeOnlyGenericArgumentSyntax();
    }

    private bool HasTypeOnlyGenericArgumentSyntax()
    {
        var bracketDepth = 0;
        var parenDepth = 0;
        for (var offset = 0; offset < 64; offset++)
        {
            var token = ctx.Peek(offset);
            if (token is EofToken)
            {
                return false;
            }

            var text = ctx.GetText(token);
            switch (text)
            {
                case "[":
                    bracketDepth++;
                    if (bracketDepth > 1)
                    {
                        return true;
                    }
                    break;
                case "]":
                    bracketDepth--;
                    if (bracketDepth <= 0)
                    {
                        return false;
                    }
                    break;
                case "(":
                    parenDepth++;
                    break;
                case ")" when parenDepth > 0:
                    parenDepth--;
                    break;
                case "->" or "need" when bracketDepth == 1:
                    return true;
            }
        }

        return false;
    }

    private bool HasTopLevelGenericArgumentSeparator()
    {
        var bracketDepth = 0;
        var nestedDepth = 0;
        for (var offset = 0; offset < 64; offset++)
        {
            var token = ctx.Peek(offset);
            if (token is EofToken)
            {
                return false;
            }

            var text = ctx.GetText(token);
            switch (text)
            {
                case "[":
                    bracketDepth++;
                    break;
                case "]":
                    bracketDepth--;
                    if (bracketDepth <= 0)
                    {
                        return false;
                    }
                    break;
                case "(" or "{":
                    nestedDepth++;
                    break;
                case ")" or "}" when nestedDepth > 0:
                    nestedDepth--;
                    break;
                case "," when bracketDepth == 1 && nestedDepth == 0:
                    return true;
            }
        }

        return false;
    }

    private static BinaryOp MapBinaryOp(string op) => op switch
    {
        "|>"  => BinaryOp.Pipe,
        ">>=" => BinaryOp.Bind,
        "??"  => BinaryOp.Coalesce,
        "+"   => BinaryOp.Add,
        "-"   => BinaryOp.Subtract,
        "++"  => BinaryOp.Concat,
        "<>"  => BinaryOp.Append,
        "*"   => BinaryOp.Multiply,
        "/"   => BinaryOp.Divide,
        "%"   => BinaryOp.Modulo,
        "<$>" => BinaryOp.Fmap,
        "<*>" => BinaryOp.Ap,
        "+:"  => BinaryOp.Prepend,
        ":+"  => BinaryOp.AppendLast,
        ">>>" => BinaryOp.ComposeRight,
        "<<<" => BinaryOp.ComposeLeft,
        "=="  => BinaryOp.Equal,
        "!="  => BinaryOp.NotEqual,
        "<"   => BinaryOp.Less,
        ">"   => BinaryOp.Greater,
                "<="  => BinaryOp.LessEqual,
                ">="  => BinaryOp.GreaterEqual,
                "&&"  => BinaryOp.And,
                "||"  => BinaryOp.Or,
                "<<"  => BinaryOp.ShiftLeft,
                ">>"  => BinaryOp.ShiftRight,
                "&"   => BinaryOp.BitAnd,
                "^"   => BinaryOp.BitXor,
                "|"   => BinaryOp.BitOr,
                _ => BinaryOp.Add
    };

    private static UnaryOp MapUnaryOp(string op) => op switch
    {
        "-"    => UnaryOp.Negate,
        "!"    => UnaryOp.Not,
        "*"    => UnaryOp.Deref,
        "ref"  => UnaryOp.Ref,
        "mref" => UnaryOp.MRef,
        _ => UnaryOp.Negate
    };

    private static bool IsPatternLike(EidosAstNode expr)
    {
        return expr is CtorExpr or TupleExpr or IdentifierExpr or LiteralExpr or ListExpr;
    }

    private static Pattern? ExprToPattern(EidosAstNode expr)
    {
        if (expr is CtorExpr ctor)
        {
            var pat = new CtorPattern();
            pat.SetConstructorName(ctor.ConstructorName);
            foreach (var arg in ctor.PositionalArgs)
            {
                var inner = ExprToPattern(arg);
                if (inner != null) pat.AddPositionalPattern(inner);
            }
            return pat;
        }

        if (expr is TupleExpr tuple)
        {
            var pat = new TuplePattern();
            foreach (var elem in tuple.Elements)
            {
                var inner = ExprToPattern(elem);
                if (inner != null) pat.Elements.Add(inner);
            }
            return pat;
        }

        if (expr is ListExpr list)
        {
            var pat = new ListPattern();
            if (list.HasRest)
            {
                for (int i = 0; i < list.Elements.Count - 1; i++)
                {
                    var inner = ExprToPattern(list.Elements[i]);
                    if (inner != null) pat.Elements.Add(inner);
                }
                if (list.Elements.Count > 0)
                {
                    var restInner = ExprToPattern(list.Elements[^1]);
                    pat.HasRestMarker = true;
                    pat.RestPattern = restInner;
                }
            }
            else
            {
                foreach (var elem in list.Elements)
                {
                    var inner = ExprToPattern(elem);
                    if (inner != null) pat.Elements.Add(inner);
                }
            }
            return pat;
        }

        if (expr is IdentifierExpr ident)
        {
            var pat = new VarPattern();
            pat.SetName(ident.Name);
            return pat;
        }

        if (expr is LiteralExpr lit && lit.RawText == "()")
        {
            return new TuplePattern();
        }

        if (expr is LiteralExpr literal)
        {
            var pat = new LiteralPattern();
            pat.SetSpan(literal.Span);
            pat.SetLiteral(string.IsNullOrWhiteSpace(literal.RawText)
                ? literal.Value?.ToString() ?? string.Empty
                : literal.RawText);
            return pat;
        }

        return null;
    }
}
