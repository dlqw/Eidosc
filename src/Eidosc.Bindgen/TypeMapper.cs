using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Eidosc.Bindgen.Models;

namespace Eidosc.Bindgen;

// Layout and symbol resolution belong to one header and one C data model.
internal sealed record AbiType(string Name, int Size, int Alignment, string? Callback = null)
{
    public static AbiType Scalar(string name, int size) => new(name, size, size);
}

internal sealed record Field(CFieldInfo Source, AbiType Type, int Offset);
internal sealed record RecordLayout(CStructInfo Source, AbiType Type, List<Field> Fields);

internal sealed class TypeMapper
{
    private const string Windows = "x86_64-pc-windows-msvc";
    private const string Arm = "aarch64-unknown-linux-gnu";
    private const string Linux = "x86_64-unknown-linux-gnu";

    private readonly Dictionary<string, string> aliases = new(StringComparer.Ordinal);
    private readonly Dictionary<string, CStructInfo> records = new(StringComparer.Ordinal);
    private readonly Dictionary<string, CEnumInfo> enums = new(StringComparer.Ordinal);
    private readonly Dictionary<CStructInfo, RecordLayout> layouts = [];
    private readonly HashSet<CStructInfo> visiting = [];
    private readonly HashSet<string> resolving = new(StringComparer.Ordinal);
    private readonly string target;
    private readonly bool explicitTarget;

    public TypeMapper(CHeaderIr ir, string? target)
    {
        if (ir.Target != null && target != null && ir.Target != target)
            throw new InvalidDataException($"IR target {ir.Target} differs from --target {target}");
        explicitTarget = (target ?? ir.Target) != null;
        this.target = target ?? ir.Target ?? (OperatingSystem.IsWindows() ? Windows :
            RuntimeInformation.ProcessArchitecture == Architecture.Arm64 ? Arm : Linux);
        if (this.target is not (Windows or Arm or Linux))
            throw new InvalidDataException($"unsupported C target '{this.target}'");

        foreach (var st in ir.Structs)
            Register(records, "struct", st.Name, st.TypedefName, st);
        foreach (var en in ir.Enums)
            Register(enums, "enum", en.Name, en.TypedefName, en);
        foreach (var td in ir.Typedefs)
        {
            Names.Identifier(td.Name);
            if (!aliases.TryAdd(td.Name, td.Underlying))
                throw new InvalidDataException($"duplicate typedef {td.Name}");
        }
    }

    private static void Register<T>(Dictionary<string, T> table, string tag, string name, string? alias, T entry)
    {
        if (name.Length > 0)
        {
            Names.Identifier(name);
            if (!table.TryAdd($"{tag} {name}", entry))
                throw new InvalidDataException($"duplicate {tag} {name}");
        }
        if (!string.IsNullOrEmpty(alias))
        {
            Names.Identifier(alias);
            if (!table.TryAdd(alias, entry))
                throw new InvalidDataException($"duplicate typedef {alias}");
        }
        // A bare tag occurs in some extractors even without a typedef.
        if (name.Length > 0 && !table.TryAdd(name, entry) && !ReferenceEquals(table[name], entry))
            throw new InvalidDataException($"ambiguous {tag} name '{name}'");
    }

    private static int Align(int n, int a) => checked((n + a - 1) / a * a);

    private static void Verify(string owner, string property, int? recorded, int actual)
    {
        if (recorded != null && recorded != actual)
            throw new InvalidDataException($"{owner}: {property} is {recorded}, expected {actual}");
    }

    public RecordLayout Layout(CStructInfo st)
    {
        if (layouts.TryGetValue(st, out var layout)) return layout;
        if (st.IsUnion || st.IsPacked || st.Fields.Count == 0)
            throw new InvalidDataException($"union, packed or incomplete record '{st.EffectiveName}'");
        if (!visiting.Add(st))
            throw new InvalidDataException($"recursive by-value record '{st.EffectiveName}'");
        try
        {
            var fields = new List<Field>();
            var offset = 0;
            var alignment = 1;
            foreach (var f in st.Fields)
            {
                var key = $"{st.EffectiveName}.{f.Name}";
                Names.Identifier(f.Name);
                if (f.IsBitfield || f.BitWidth != null)
                    throw new InvalidDataException($"{key}: bit-fields cannot cross the C boundary");
                var t = Map(f.Type);
                if (t.Size == 0) throw new InvalidDataException($"{key}: void field");
                offset = Align(offset, t.Alignment);
                Verify(key, "offset", f.Offset, offset);
                Verify(key, "size", f.Size, t.Size);
                fields.Add(new(f, t, offset));
                offset = checked(offset + t.Size);
                alignment = Math.Max(alignment, t.Alignment);
            }
            var size = Align(offset, alignment);
            Verify(st.EffectiveName, "size", st.Size, size);
            Verify(st.EffectiveName, "alignment", st.Alignment, alignment);
            var type = new AbiType(Names.Type(st.EffectiveName), size, alignment);
            return layouts[st] = new(st, type, fields);
        }
        finally
        {
            visiting.Remove(st);
        }
    }

    public static AbiType EnumType(CEnumInfo en)
    {
        bool signed = en.UnderlyingIsSigned ?? true;
        var t = Integer(en.Size ?? 4, !signed);
        var max = (Int128.One << (8 * t.Size - (signed ? 1 : 0))) - 1;
        var min = signed ? -max - 1 : 0;
        foreach (var item in en.Values)
            if (item.Value < min || item.Value > max)
                throw new InvalidDataException($"enumerator {item.Name} does not fit {t.Name}");
        return t;
    }

    private static AbiType Integer(int bytes, bool unsigned)
    {
        if (bytes is not (1 or 2 or 4 or 8))
            throw new InvalidDataException($"unsupported integer width {bytes} bytes");
        return AbiType.Scalar((unsigned ? "u" : "i") + (bytes * 8), bytes);
    }

    private static string Normalize(string spelling) => Regex.Replace(
        Regex.Replace(spelling, @"\b(const|volatile|restrict|__restrict|__restrict__)\b", ""),
        @"\s+", " ").Trim();

    public AbiType Map(CTypeInfo type)
    {
        var spelling = Normalize(type.Spelling.Length == 0 ? type.Name : type.Spelling);
        if (type.Kind == CTypeKind.Unknown || type.PointerDepth < 0)
            throw new InvalidDataException($"unknown type '{spelling}'");
        if (type.ArraySize != 0 || type.Kind == CTypeKind.Array || spelling.Contains('['))
            throw new InvalidDataException($"array '{spelling}' requires an explicit pointer or record");
        var result = Resolve(type, spelling);
        Verify(spelling, "size", type.Size, result.Size);
        Verify(spelling, "alignment", type.Alignment, result.Alignment);
        return result;
    }

    private AbiType Resolve(CTypeInfo type, string s)
    {
        if (type.Kind == CTypeKind.FunctionPtr || s.Contains('('))
            return Callback(type, s);
        if (type.Kind == CTypeKind.Pointer || type.PointerDepth > 0 || s.EndsWith('*'))
            return AbiType.Scalar("usize", 8);
        if (type.Kind == CTypeKind.Void)
            return AbiType.Scalar("()", 0);
        if (type.Kind == CTypeKind.Struct && !s.StartsWith("struct ", StringComparison.Ordinal)
                && records.TryGetValue("struct " + s, out var tagged))
            return Layout(tagged).Type;
        if (type.Kind == CTypeKind.Enum && !s.StartsWith("enum ", StringComparison.Ordinal)
                && enums.TryGetValue("enum " + s, out var tag))
            return EnumType(tag);
        // A tag and a typedef live in different C namespaces. In particular,
        // typedef struct node *node must resolve to the pointer outside a tag.
        if (type.Kind == CTypeKind.Typedef && aliases.ContainsKey(s) &&
            (records.ContainsKey(s) || enums.ContainsKey(s)))
            return Alias(type, s);
        if (records.TryGetValue(s, out var st)) return Layout(st).Type;
        if (enums.TryGetValue(s, out var en)) return EnumType(en);
        if (type.Kind == CTypeKind.Struct)
            throw new InvalidDataException($"missing layout for '{s}'");
        if (type.Kind == CTypeKind.Enum && type.Size != null && type.IsUnsigned != null)
            return Integer(type.Size.Value, type.IsUnsigned.Value);

        bool unsigned = type.IsUnsigned == true || s.StartsWith("unsigned ", StringComparison.Ordinal);
        int longBytes = explicitTarget ? (target == Windows ? 4 : 8) : type.Size ?? (target == Windows ? 4 : 8);
        return s switch
        {
            "void" => AbiType.Scalar("()", 0),
            "bool" or "_Bool" => AbiType.Scalar("bool", 1),
            "float" => AbiType.Scalar("f32", 4),
            "double" => AbiType.Scalar("f64", 8),
            "size_t" or "uintptr_t" => AbiType.Scalar("usize", 8),
            "intptr_t" or "ptrdiff_t" or "ssize_t" => AbiType.Scalar("isize", 8),
            "int8_t" or "signed char" => Integer(1, false),
            "uint8_t" or "unsigned char" => Integer(1, true),
            "char" => Integer(1, type.IsUnsigned ?? target == Arm),
            "int16_t" => Integer(2, false),
            "uint16_t" => Integer(2, true),
            "short" or "signed short" or "unsigned short" or "short int" or
                "signed short int" or "unsigned short int" => Integer(2, unsigned),
            "int32_t" => Integer(4, false),
            "uint32_t" => Integer(4, true),
            "int" or "signed" or "signed int" or "unsigned" or "unsigned int" =>
                Integer(4, unsigned || s == "unsigned"),
            "long" or "long int" or "signed long" or "signed long int" or
                "unsigned long" or "unsigned long int" when longBytes is 4 or 8 => Integer(longBytes, unsigned),
            "int64_t" or "intmax_t" => Integer(8, false),
            "uint64_t" or "uintmax_t" => Integer(8, true),
            "long long" or "long long int" or "signed long long" or "signed long long int" or
                "unsigned long long" or "unsigned long long int" => Integer(8, unsigned),
            _ => Alias(type, s)
        };
    }

    private AbiType Alias(CTypeInfo type, string name)
    {
        if (!aliases.TryGetValue(name, out var underlying))
            throw new InvalidDataException($"unsupported or unresolved C type '{name}'");
        if (!resolving.Add(name)) throw new InvalidDataException($"cyclic typedef '{name}'");
        try
        {
            var mapped = Map(type with { Kind = CTypeKind.Typedef, Spelling = underlying, Name = underlying });
            if (type.Kind == CTypeKind.FunctionPtr && mapped.Callback == null)
                throw new InvalidDataException($"missing callback prototype for '{name}'");
            return mapped;
        }
        finally { resolving.Remove(name); }
    }

    public static void Convention(bool variadic, string? convention)
    {
        if (variadic) throw new InvalidDataException("variadic signature");
        if (convention?.ToLowerInvariant() is not (null or "" or "c" or "cdecl" or "default"))
            throw new InvalidDataException($"unsupported calling convention '{convention}'");
    }

    public static string Signature(IEnumerable<string> parameters, string result)
    {
        var args = parameters.ToArray();
        return (args.Length == 0 ? "()" : string.Join(" -> ", args)) + " ->{FFI} " + result;
    }

    public AbiType[] Parameters(List<CParamInfo> parameters)
    {
        var args = parameters.Select(p => Map(p.Type)).ToArray();
        if (args.Length == 1 && args[0].Size == 0) return [];
        if (args.Any(t => t.Size == 0))
            throw new InvalidDataException("void must be the only parameter");
        return args;
    }

    // A C callback is a static code address, never a Callback registration token.
    private AbiType Callback(CTypeInfo type, string s)
    {
        Convention(type.IsVariadic, type.CallingConvention);
        AbiType result;
        AbiType[] args;
        if (type.ReturnType != null && type.Params != null)
        {
            result = Map(type.ReturnType);
            args = Parameters(type.Params);
        }
        else if (!s.Contains('(') && aliases.ContainsKey(s))
        {
            return Alias(type, s);
        }
        else
        {
            // Only accept complete, non-nested C prototypes. More complex
            // declarators require structured return_type and params in the IR.
            var match = Regex.Match(s, @"^([^()]+)\(\s*\*\s*\w*\s*\)\s*\(([^()]+)\)$");
            if (!match.Success) throw new InvalidDataException($"missing callback prototype for '{s}'");
            AbiType Parse(string spelling) => Map(new() { Kind = CTypeKind.Typedef, Spelling = spelling.Trim() });
            result = Parse(match.Groups[1].Value);
            var list = match.Groups[2].Value.Trim();
            args = list == "void" ? [] : list.Split(',').Select(Parse).ToArray();
        }
        if (result.Callback != null || args.Any(t => t.Callback != null || t.Size == 0))
            throw new InvalidDataException($"unsupported nested callback or void parameter in '{s}'");
        return new("usize", 8, 8, Signature(args.Select(t => t.Name), result.Name));
    }
}
