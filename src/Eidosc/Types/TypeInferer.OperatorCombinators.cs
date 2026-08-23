using Eidosc.Symbols;
using Eidosc.Ast;
using Eidosc.Ast.Expressions;
using Eidosc.Semantic;
using Eidosc.Utilities;
using Eidosc.Utils;
using Eidosc.Diagnostic;

namespace Eidosc.Types;

// 自 TypeInferer.TypeConversionAndBasics.cs 抽取的「算子组合子二元推断」方法族
//（治理阈值拆分，内容逐字搬移）：|> / >> / << / ++ / fmap / applicative / bind。

public sealed partial class TypeInferer
{
    private Type InferPipeToCandidateIdentifier(Type leftType, IdentifierExpr pipeTarget, SourceSpan span)
    {
        var candidates = GetTypeDirectedCallableCandidates(
            pipeTarget.Name,
            pipeTarget.ValueCandidateSymbolIds,
            pipeTarget.SymbolId);

        if (candidates.Count == 0)
        {
            return InferPipeBinary(leftType, SafeInferExpression(pipeTarget), span);
        }

        if (!TryResolveTypeDirectedMethodCandidate(candidates, [leftType], out var resolution))
        {
            ReportCallableResolutionFailure(
                span,
                pipeTarget.Name,
                "pipe",
                resolution,
                [leftType],
                DiagnosticMessages.NoImportedOverloadAcceptsArgumentTypes(pipeTarget.Name));
            return CreateErrorRecoveryType();
        }

        pipeTarget.SymbolId = resolution.SelectedSymbolId;
        var functionType = InferFunctionSymbolType(resolution.SelectedSymbolId, pipeTarget.Span);
        return ApplyFunctionArgument(functionType, leftType, span);
    }

    private Type InferPipeBinary(Type leftType, Type rightType, SourceSpan span)
    {
        var resolvedLeft = _substitution.Apply(leftType);
        var resolvedRight = _substitution.Apply(rightType);
        if (ContainsErrorRecoveryType(resolvedLeft) || ContainsErrorRecoveryType(resolvedRight))
        {
            return CreateErrorRecoveryType();
        }

        try
        {
            return ApplyFunctionType(resolvedRight, resolvedLeft, span);
        }
        catch (TypeInferenceException ex)
        {
            AddError(span, DiagnosticMessages.PipeTargetNotCallable(ex.Message));
            return CreateErrorRecoveryType();
        }
    }

    private Type InferComposeBinary(Type leftType, Type rightType, bool leftToRight, SourceSpan span)
    {
        var resolvedLeft = _substitution.Apply(leftType);
        var resolvedRight = _substitution.Apply(rightType);
        if (ContainsErrorRecoveryType(resolvedLeft) || ContainsErrorRecoveryType(resolvedRight))
        {
            return CreateErrorRecoveryType();
        }

        var inputType = _substitution.FreshTypeVariable();
        var middleType = _substitution.FreshTypeVariable();
        var outputType = _substitution.FreshTypeVariable();

        var leftExpected = leftToRight
            ? CreateUnaryFunctionType(inputType, middleType)
            : CreateUnaryFunctionType(middleType, outputType);
        var rightExpected = leftToRight
            ? CreateUnaryFunctionType(middleType, outputType)
            : CreateUnaryFunctionType(inputType, middleType);

        if (!TryUnifyOperatorType(leftExpected, resolvedLeft, span, DiagnosticMessages.ComposeLeftOperandMustBeCallable) ||
            !TryUnifyOperatorType(rightExpected, resolvedRight, span, DiagnosticMessages.ComposeRightOperandMustBeCallable))
        {
            return CreateErrorRecoveryType();
        }

        return CreateUnaryFunctionType(_substitution.Apply(inputType), _substitution.Apply(outputType));
    }

    private Type InferAppendBinary(Type leftType, Type rightType, SourceSpan span)
    {
        var resolvedLeft = _substitution.Apply(leftType);
        var resolvedRight = _substitution.Apply(rightType);
        if (ContainsErrorRecoveryType(resolvedLeft) || ContainsErrorRecoveryType(resolvedRight))
        {
            return CreateErrorRecoveryType();
        }

        var result = TryUnify(resolvedLeft, resolvedRight, span, DiagnosticMessages.AppendOperandsMustHaveSameType);
        return ContainsErrorRecoveryType(result)
            ? CreateErrorRecoveryType()
            : _substitution.Apply(result);
    }

    private Type InferFmapBinary(Type functionType, Type containerType, SourceSpan span)
    {
        var resolvedFunction = _substitution.Apply(functionType);
        var resolvedContainer = _substitution.Apply(containerType);
        if (ContainsErrorRecoveryType(resolvedFunction) || ContainsErrorRecoveryType(resolvedContainer))
        {
            return CreateErrorRecoveryType();
        }

        var inputType = _substitution.FreshTypeVariable();
        var outputType = _substitution.FreshTypeVariable();

        if (!TryUnifyOperatorType(
                CreateUnaryFunctionType(inputType, outputType),
                resolvedFunction,
                span,
                DiagnosticMessages.FmapLeftOperandMustBeCallable))
        {
            return CreateErrorRecoveryType();
        }

        if (!TryCreateUnaryContainerTypes(
                resolvedContainer,
                inputType,
                outputType,
                out var expectedContainer,
                out var resultContainer))
        {
            AddError(span, DiagnosticMessages.FmapRightOperandMustBeUnaryTypeConstructorValue(resolvedContainer));
            return CreateErrorRecoveryType();
        }

        if (!TryUnifyOperatorType(expectedContainer, resolvedContainer, span, DiagnosticMessages.FmapRightOperandTypeMismatch))
        {
            return CreateErrorRecoveryType();
        }

        return _substitution.Apply(resultContainer);
    }

    private Type InferApplicativeApplyBinary(Type functionContainerType, Type valueContainerType, SourceSpan span)
    {
        var resolvedFunctionContainer = _substitution.Apply(functionContainerType);
        var resolvedValueContainer = _substitution.Apply(valueContainerType);
        if (ContainsErrorRecoveryType(resolvedFunctionContainer) || ContainsErrorRecoveryType(resolvedValueContainer))
        {
            return CreateErrorRecoveryType();
        }

        var inputType = _substitution.FreshTypeVariable();
        var outputType = _substitution.FreshTypeVariable();
        var functionType = CreateUnaryFunctionType(inputType, outputType);

        if (!TryCreateBinaryContainerTypes(
                resolvedFunctionContainer,
                resolvedValueContainer,
                functionType,
                inputType,
                outputType,
                out var expectedFunctionContainer,
                out var expectedValueContainer,
                out var resultContainer))
        {
            AddError(
                span,
                DiagnosticMessages.ApplicativeApplyOperandsMustShareUnaryTypeConstructor(resolvedFunctionContainer, resolvedValueContainer));
            return CreateErrorRecoveryType();
        }

        if (!TryUnifyOperatorType(expectedFunctionContainer, resolvedFunctionContainer, span, DiagnosticMessages.ApplicativeApplyLeftOperandTypeMismatch) ||
            !TryUnifyOperatorType(expectedValueContainer, resolvedValueContainer, span, DiagnosticMessages.ApplicativeApplyRightOperandTypeMismatch))
        {
            return CreateErrorRecoveryType();
        }

        return _substitution.Apply(resultContainer);
    }

    private Type InferBindBinary(Type monadicType, Type binderType, SourceSpan span)
    {
        var resolvedMonadic = _substitution.Apply(monadicType);
        var resolvedBinder = _substitution.Apply(binderType);
        if (ContainsErrorRecoveryType(resolvedMonadic) || ContainsErrorRecoveryType(resolvedBinder))
        {
            return CreateErrorRecoveryType();
        }

        var inputType = _substitution.FreshTypeVariable();
        var outputType = _substitution.FreshTypeVariable();
        if (!TryCreateUnaryContainerTypes(
                resolvedMonadic,
                inputType,
                outputType,
                out var expectedMonadic,
                out var resultContainer))
        {
            AddError(span, DiagnosticMessages.BindLeftOperandMustBeUnaryTypeConstructorValue(resolvedMonadic));
            return CreateErrorRecoveryType();
        }

        var expectedBinder = CreateUnaryFunctionType(inputType, resultContainer);
        if (!TryUnifyOperatorType(expectedMonadic, resolvedMonadic, span, DiagnosticMessages.BindLeftOperandTypeMismatch) ||
            !TryUnifyOperatorType(expectedBinder, resolvedBinder, span, DiagnosticMessages.BindRightOperandMustReturnSameMonadicType))
        {
            return CreateErrorRecoveryType();
        }

        return _substitution.Apply(resultContainer);
    }
}
