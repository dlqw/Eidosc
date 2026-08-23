using Eidosc.Symbols;
using Eidosc.Ast;
using Eidosc.Ast.Expressions;
using Eidosc.Semantic;
using Eidosc.Utilities;
using Eidosc.Utils;
using Eidosc.Diagnostic;

namespace Eidosc.Types;

// 自 TypeInferer.Expressions.cs 抽取的「期望类型可调用候选解析与打分」方法族
//（治理阈值拆分，内容逐字搬移）：按期望函数类型对重载候选定向、打分与择优。

public sealed partial class TypeInferer
{
    private bool TryResolveExpectedCallableCandidate(
        IReadOnlyList<SymbolId> candidates,
        Type expectedType,
        string callableName,
        SourceSpan span,
        out SymbolId selectedCandidate)
    {
        selectedCandidate = SymbolId.None;
        var viableCandidates = new List<SymbolId>();
        var bestCandidates = new List<SymbolId>();
        var bestScore = int.MinValue;
        foreach (var candidate in candidates)
        {
            if (!TryScoreExpectedCallableCandidate(candidate, expectedType, out var score))
            {
                continue;
            }

            viableCandidates.Add(candidate);
            if (score > bestScore)
            {
                bestScore = score;
                bestCandidates.Clear();
                bestCandidates.Add(candidate);
            }
            else if (score == bestScore)
            {
                bestCandidates.Add(candidate);
            }
        }

        if (bestCandidates.Count == 1)
        {
            selectedCandidate = bestCandidates[0];
            return true;
        }

        if (bestCandidates.Count > 1)
        {
            var resolution = TypeDirectedCandidateResolution.Ambiguous(
                bestCandidates,
                candidates.Count,
                viableCandidates.Count,
                bestScore);
            AddStructuredErrorDiagnostic(
                CreateAmbiguousCallableDiagnostic(
                    span,
                    callableName,
                    "function-reference",
                    resolution,
                    [expectedType]),
                span);
            return false;
        }

        AddError(span, DiagnosticMessages.NoImportedOverloadAcceptsArgumentTypes(callableName));
        return false;
    }

    private bool TryScoreExpectedCallableCandidate(SymbolId candidate, Type expectedType, out int score)
    {
        score = int.MinValue;
        var trial = _substitution.Clone();
        if (!TryGetFunctionTypeForTrial(candidate, trial, out var functionType))
        {
            return false;
        }

        var candidateTypeBeforeUnify = trial.Apply(functionType);
        var expectedTypeBeforeUnify = trial.Apply(expectedType);
        var scoringTrial = trial.Clone();
        try
        {
            trial.Unify(candidateTypeBeforeUnify, expectedTypeBeforeUnify);
        }
        catch (TypeInferenceException)
        {
            return false;
        }

        score = ScoreCallableSpecificity(candidateTypeBeforeUnify, expectedTypeBeforeUnify, scoringTrial);
        return true;
    }

    private static int ScoreCallableSpecificity(Type candidateType, Type expectedType, Substitution trial)
    {
        var candidateParams = CollectCallableParamTypes(candidateType, trial);
        var expectedParams = CollectCallableParamTypes(expectedType, trial);
        var score = 0;
        var count = Math.Min(candidateParams.Count, expectedParams.Count);
        for (var i = 0; i < count; i++)
        {
            score += ScoreExpectedTypeMatch(candidateParams[i], expectedParams[i], trial) * 8;
        }

        score += ScoreExpectedTypeMatch(
            ResolveCallableReturnType(candidateType, trial),
            ResolveCallableReturnType(expectedType, trial),
            trial);
        return score;
    }

    private static List<Type> CollectCallableParamTypes(Type type, Substitution trial)
    {
        var result = new List<Type>();
        var current = trial.Apply(type);
        while (current is TyFun function)
        {
            result.AddRange(function.Params.Select(param => trial.Apply(param)));
            current = trial.Apply(function.Result);
        }

        return result;
    }

    private static Type ResolveCallableReturnType(Type type, Substitution trial)
    {
        var current = trial.Apply(type);
        while (current is TyFun function)
        {
            current = trial.Apply(function.Result);
        }

        return current;
    }

    private static int ScoreExpectedTypeMatch(Type candidateType, Type expectedType, Substitution trial)
    {
        var candidate = trial.Apply(candidateType);
        var expected = trial.Apply(expectedType);
        return (candidate, expected) switch
        {
            (TyVar, _) => 1,
            (TyCon left, TyCon right) when left.Symbol.IsValid && left.Symbol.Equals(right.Symbol) =>
                8 + ScoreTypeArguments(left.Args, right.Args, trial),
            (TyCon left, TyCon right) when string.Equals(left.Name, right.Name, StringComparison.Ordinal) =>
                6 + ScoreTypeArguments(left.Args, right.Args, trial),
            (TyFun left, TyFun right) => 4 + ScoreFunctionTypeShape(left, right, trial),
            (TyRef left, TyRef right) => 4 + ScoreExpectedTypeMatch(left.Inner, right.Inner, trial),
            (TyMutRef left, TyMutRef right) => 4 + ScoreExpectedTypeMatch(left.Inner, right.Inner, trial),
            _ => 2
        };
    }

    private static int ScoreTypeArguments(
        IReadOnlyList<Type> candidateArgs,
        IReadOnlyList<Type> expectedArgs,
        Substitution trial)
    {
        var score = 0;
        var count = Math.Min(candidateArgs.Count, expectedArgs.Count);
        for (var i = 0; i < count; i++)
        {
            score += ScoreExpectedTypeMatch(candidateArgs[i], expectedArgs[i], trial);
        }

        return score;
    }

    private static int ScoreFunctionTypeShape(TyFun candidate, TyFun expected, Substitution trial)
    {
        var score = 0;
        var count = Math.Min(candidate.Params.Count, expected.Params.Count);
        for (var i = 0; i < count; i++)
        {
            score += ScoreExpectedTypeMatch(candidate.Params[i], expected.Params[i], trial);
        }

        return score + ScoreExpectedTypeMatch(candidate.Result, expected.Result, trial);
    }
}
