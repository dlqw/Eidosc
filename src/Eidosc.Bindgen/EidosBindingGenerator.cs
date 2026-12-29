using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;
using Eidosc.Bindgen.Models;

namespace Eidosc.Bindgen;

internal static class Names
{
    public static void Identifier(string value)
    {
        if (!Regex.IsMatch(value, @"\A[A-Za-z_][A-Za-z_0-9]*\z"))
            throw new InvalidDataException($"invalid or missing C identifier '{value}'");
    }

    public static bool Reserved(string name) => name is "fn" or "match" or "union" or "module"
        or "pub" or "unsafe" or "extern" or "opaque" or "impl" or "protocol" or "forall" or "dyn"
        or "where" or "if" or "orelse" or "quote" or "macro" or "true" or "false" or "_";

    public static string Type(string name)
    {
        Identifier(name);
        return name[0] == '_' ? "C" + name : char.ToUpperInvariant(name[0]) + name[1..];
    }

    public static string Module(string library)
    {
        if (!Regex.IsMatch(library, @"\A[A-Za-z_0-9][A-Za-z_0-9.-]*\z"))
            throw new InvalidDataException($"invalid library name '{library}'");
        var name = library.Replace('-', '_').Replace('.', '_');
        return Type((char.IsAsciiDigit(name[0]) ? "C_" : "") + name) + "_ffi";
    }

    public static string Value(string name)
    {
        Identifier(name);
        var value = Regex.Replace(name, @"([A-Z]+)([A-Z][a-z])", "$1_$2");
        value = Regex.Replace(value, @"([a-z0-9])([A-Z])", "$1_$2").ToLowerInvariant();
        return Reserved(value) ? value + "_" : value;
    }
}

internal sealed record Bindings(string Source, string? LayoutChecks, List<string> Diagnostics);

internal sealed class EidosBindingGenerator
{
    private readonly CHeaderIr ir;
    private readonly string module;
    private readonly TypeMapper types;
    private readonly StringBuilder code = new();
    private readonly CShimGenerator checks = new();
    private readonly HashSet<string> used = new(StringComparer.Ordinal);
    private readonly List<string> diagnostics = [];

    public EidosBindingGenerator(CHeaderIr ir, string library, string? target)
    {
        this.ir = ir;
        module = Names.Module(library);
        types = new(ir, target);
    }

    public Bindings Generate()
    {
        code.AppendLine($"pub {module} :: module {{");
        foreach (var en in ir.Enums)
            Generate($"enum {en.EffectiveName}", () => Enum(en));
        foreach (var st in ir.Structs)
            Generate($"struct {st.EffectiveName}", () => Record(types.Layout(st)));
        foreach (var fn in ir.Functions)
            Generate($"function {fn.Name}", () => Function(fn));
        code.AppendLine("}");
        return new(code.ToString(), checks.Generate(ir.Header), diagnostics);
    }

    private void Generate(string context, Action emit)
    {
        try { emit(); }
        catch (InvalidDataException e) { diagnostics.Add($"{context}: {e.Message}"); }
    }

    private void Reserve(string name)
    {
        // A conflict cannot be skipped independently. It could change which
        // record a previously emitted signature refers to.
        if (!used.Add(name))
            throw new ArgumentException($"duplicate Eidos declaration '{name}'");
    }

    private void Enum(CEnumInfo en)
    {
        var t = TypeMapper.EnumType(en);
        var names = en.Values.Select(v => Names.Value(v.Name)).ToArray();
        foreach (var name in names) Reserve(name);
        foreach (var (item, name) in en.Values.Zip(names))
        {
            var literal = item.Value.ToString(CultureInfo.InvariantCulture);
            code.AppendLine($"    pub {name} :: () -> {t.Name} {{ () => {literal} }}");
        }
        checks.Enum(en, t);
    }

    private void Record(RecordLayout layout)
    {
        var name = layout.Type.Name;
        var fields = layout.Fields.Select(f => Names.Value(f.Source.Name)).ToArray();
        if (fields.Distinct(StringComparer.Ordinal).Count() != fields.Length)
            throw new ArgumentException($"duplicate Eidos field in {name}");
        Reserve(name);
        code.AppendLine("    @repr(C)");
        code.AppendLine($"    pub {name} :: union {{");
        code.AppendLine($"        {name}(");
        for (var i = 0; i < fields.Length; i++)
        {
            var type = layout.Fields[i].Type;
            var comma = i == fields.Length - 1 ? "" : ",";
            var callback = type.Callback == null ? "" : $" // C function address: {type.Callback}";
            code.AppendLine($"            {fields[i]}: {type.Name}{comma}{callback}");
        }
        code.AppendLine("        )");
        code.AppendLine("    }");
        checks.Record(layout);
    }

    private void Function(CFunctionInfo fn)
    {
        Names.Identifier(fn.Name);
        if (Names.Reserved(fn.Name) || fn.Name is "main" or "eidos_host_abort" or "eidos_host_alloc"
            or "eidos_host_realloc" or "eidos_host_free" or "eidos_host_putchar")
            throw new InvalidDataException("reserved symbol requires a C wrapper with another name");
        if (fn.IsStatic || fn.IsInline)
            throw new InvalidDataException("static or inline function requires an externally linked C wrapper");
        TypeMapper.Convention(fn.IsVariadic, fn.CallingConvention);
        var args = types.Parameters(fn.Params);
        var result = types.Map(fn.ReturnType);
        Reserve(fn.Name);
        var signature = TypeMapper.Signature(args.Select(t => t.Name), result.Name);
        if (result.Callback != null)
            code.AppendLine($"    // Returns a C function address: {result.Callback}");
        // The identifier on an Eidos extern is also its exact linker symbol.
        code.AppendLine($"    pub extern \"C\" {fn.Name}: {signature};");

        if (!args.Any(t => t.Callback != null)) return;
        var wrapper = Names.Value(fn.Name) + "_with_callback";
        Reserve(wrapper);
        var checkedArgs = args.Select(t => t.Callback == null ? t.Name : $"Memory.FunctionAddress({t.Callback})");
        var names = args.Select((_, i) => $"arg{i}" == fn.Name ? $"_arg{i}" : $"arg{i}").ToArray();
        var pass = args.Select((t, i) => t.Callback == null ? names[i] : $"Memory.functionValue({names[i]})");
        code.AppendLine($"    pub {wrapper} :: {TypeMapper.Signature(checkedArgs, result.Name)} {{");
        code.AppendLine($"        ({string.Join(", ", names)}) => unsafe {{ {fn.Name}({string.Join(", ", pass)}) }},");
        code.AppendLine("    }");
    }
}
