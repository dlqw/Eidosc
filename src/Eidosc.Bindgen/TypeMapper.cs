using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Eidosc.Bindgen.Models;

namespace Eidosc.Bindgen;

// Layout and symbol resolution belong to one header and one C data model.
internal sealed record AbiType(string Name, int Size, int Alignment, string? Callback = null, bool? Unsigned = null)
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

    public TypeMapper(CHeaderIr ir, string? target)
    {
        if (ir.Target != null && target != null && ir.Target != target)
            throw new InvalidDataException($"IR target {ir.Target} differs from --target {target}");
        this.target = target ?? ir.Target ?? HostTarget();
        if (this.target is not (Windows or Arm or Linux))
            throw new InvalidDataException($"unsupported C target '{this.target}'");

        foreach (var st in ir.Structs)
            Register(records, "struct", st.Name, st.TypedefName, st);
        foreach (var en in ir.Enums)
        {
            if (records.ContainsKey("struct " + en.Name) ||
                en.TypedefName != null && records.ContainsKey(en.TypedefName))
                throw new InvalidDataException($"conflicting struct and enum declarations for '{en.EffectiveName}'");
            Register(enums, "enum", en.Name, en.TypedefName, en);
        }
        foreach (var td in ir.Typedefs)
        {
            Names.Identifier(td.Name);
            if (!aliases.TryAdd(td.Name, td.Underlying))
                throw new InvalidDataException($"duplicate typedef {td.Name}");
            if (records.TryGetValue(td.Name, out var st))
                CheckTagAlias(td, "struct", st.Name);
            if (enums.TryGetValue(td.Name, out var en))
                CheckTagAlias(td, "enum", en.Name);
        }
    }

    private static string HostTarget() => RuntimeInformation.ProcessArchitecture switch
    {
        Architecture.X64 when OperatingSystem.IsWindows() => Windows,
        Architecture.X64 when OperatingSystem.IsLinux() => Linux,
        Architecture.Arm64 when OperatingSystem.IsLinux() => Arm,
        _ => throw new InvalidDataException("unsupported host ABI, specify --target")
    };

    private static void CheckTagAlias(CTypedefInfo td, string tag, string name)
    {
        var underlying = Normalize(td.Underlying);
        var expected = name.Length == 0 ? td.Name : name;
        if (underlying != expected && underlying != $"{tag} {expected}")
            throw new InvalidDataException($"conflicting typedef '{td.Name}' for {tag} {expected}");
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
        return new((unsigned ? "u" : "i") + (bytes * 8), bytes, bytes, Unsigned: unsigned);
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
        Convention(type.IsVariadic, type.CallingConvention);
        var result = Resolve(type, spelling);
        if (type.Name.Length > 0 && type.Spelling.Length > 0 && type.PointerDepth == 0 &&
            type.Kind is CTypeKind.Primitive or CTypeKind.Typedef or CTypeKind.ConstQualified &&
            !spelling.EndsWith('*') && result.Callback == null)
        {
            var name = Normalize(type.Name);
            if (name != spelling)
            {
                var declared = aliases.ContainsKey(name) ? Alias(type, name) : Scalar(type, name);
                if (declared != null && !Compatible(declared, result))
                    throw new InvalidDataException($"conflicting name '{name}' and spelling '{spelling}'");
            }
        }
        Verify(spelling, "size", type.Size, result.Size);
        Verify(spelling, "alignment", type.Alignment, result.Alignment);
        if (type.IsUnsigned != null && result.Unsigned != null && type.IsUnsigned != result.Unsigned)
            throw new InvalidDataException($"{spelling}: conflicting integer signedness");
        return result;
    }

    private AbiType Resolve(CTypeInfo type, string s)
    {
        if (type.Kind == CTypeKind.FunctionPtr || s.Contains('(') || type.ReturnType != null || type.Params != null)
            return Callback(type, s);
        if (type.Kind == CTypeKind.Pointer || type.PointerDepth > 0 || s.EndsWith('*'))
            return AbiType.Scalar("usize", 8);
        if (type.Kind == CTypeKind.Void)
        {
            if (s is not ("" or "void")) throw new InvalidDataException($"conflicting void spelling '{s}'");
            return AbiType.Scalar("()", 0);
        }
        // Explicit tag kinds can carry a bare tag. In a normal type spelling,
        // typedefs take precedence, including in const-qualified declarations.
        if (type.Kind == CTypeKind.Struct)
        {
            if (records.TryGetValue("struct " + s, out var tagged) || records.TryGetValue(s, out tagged))
                return Layout(tagged).Type;
            throw new InvalidDataException($"missing layout for '{s}'");
        }
        if (type.Kind == CTypeKind.Enum)
        {
            if (enums.TryGetValue("enum " + s, out var tag) || enums.TryGetValue(s, out tag))
                return EnumType(tag);
            if (type.Size != null && type.IsUnsigned != null)
                return Integer(type.Size.Value, type.IsUnsigned.Value);
            throw new InvalidDataException($"missing enum representation for '{s}'");
        }
        if (records.TryGetValue(s, out var st)) return Layout(st).Type;
        if (enums.TryGetValue(s, out var en)) return EnumType(en);
        if (aliases.ContainsKey(s)) return Alias(type, s);
        if (Scalar(type, s) is { } scalar) return scalar;
        if (records.TryGetValue("struct " + s, out var record)) return Layout(record).Type;
        if (enums.TryGetValue("enum " + s, out var enumeration)) return EnumType(enumeration);
        throw new InvalidDataException($"unsupported or unresolved C type '{s}'");
    }

    private AbiType? Scalar(CTypeInfo type, string s)
    {
        bool unsigned = s.StartsWith("unsigned ", StringComparison.Ordinal);
        return s switch
        {
            "void" => AbiType.Scalar("()", 0),
            "bool" or "_Bool" => AbiType.Scalar("bool", 1),
            "float" => AbiType.Scalar("f32", 4),
            "double" => AbiType.Scalar("f64", 8),
            "size_t" or "uintptr_t" => new("usize", 8, 8, Unsigned: true),
            "intptr_t" or "ptrdiff_t" or "ssize_t" => new("isize", 8, 8, Unsigned: false),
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
                "unsigned long" or "unsigned long int" => Integer(target == Windows ? 4 : 8, unsigned),
            "int64_t" or "intmax_t" => Integer(8, false),
            "uint64_t" or "uintmax_t" => Integer(8, true),
            "long long" or "long long int" or "signed long long" or "signed long long int" or
                "unsigned long long" or "unsigned long long int" => Integer(8, unsigned),
            _ => null
        };
    }

    private static bool Compatible(AbiType a, AbiType b) =>
        a == b || a.Unsigned != null && a.Unsigned == b.Unsigned && a.Size == b.Size;

    private AbiType Alias(CTypeInfo type, string name)
    {
        if (!aliases.TryGetValue(name, out var underlying))
            throw new InvalidDataException($"unsupported or unresolved C type '{name}'");
        if (!resolving.Add(name)) throw new InvalidDataException($"cyclic typedef '{name}'");
        try
        {
            var mapped = Map(new() { Kind = CTypeKind.Typedef, Spelling = underlying, IsUnsigned = type.IsUnsigned });
            // C11 permits a library to define its own bool. Fixed-width and
            // platform integer names must agree with their underlying types.
            if (name == "bool" || Scalar(type, name) is not { } expected) return mapped;
            if (!Compatible(mapped, expected))
                throw new InvalidDataException($"conflicting typedef '{name}' for '{underlying}'");
            return expected;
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
        if (type.PointerDepth > 1 || s.EndsWith('*'))
            throw new InvalidDataException($"expected a single callback pointer for '{s}'");
        if ((type.ReturnType == null) != (type.Params == null))
            throw new InvalidDataException($"incomplete callback prototype for '{s}'");
        AbiType? prototype = null;
        void Check(AbiType next)
        {
            if (next.Callback == null || prototype != null && prototype != next)
                throw new InvalidDataException($"conflicting callback prototype for '{s}'");
            prototype = next;
        }

        if (type.ReturnType != null && type.Params != null)
            Check(Prototype(s, Map(type.ReturnType), Parameters(type.Params)));
        if (aliases.ContainsKey(s)) Check(Alias(type, s));
        if (type.Name != s && aliases.ContainsKey(type.Name)) Check(Alias(type, type.Name));
        if (s.Contains('('))
        {
            // A supplied textual prototype must be complete and non-nested.
            var match = Regex.Match(s, @"^([^()]+)\(\s*\*\s*\w*\s*\)\s*\(([^()]+)\)$");
            if (!match.Success) throw new InvalidDataException($"missing callback prototype for '{s}'");
            AbiType Parse(string spelling) => Map(new() { Kind = CTypeKind.Typedef, Spelling = spelling.Trim() });
            var list = match.Groups[2].Value.Trim();
            Check(Prototype(s, Parse(match.Groups[1].Value), list == "void" ? [] : list.Split(',').Select(Parse).ToArray()));
        }
        else if (!aliases.ContainsKey(s) && type.Kind != CTypeKind.FunctionPtr)
            throw new InvalidDataException($"unexpected callback prototype for '{s}'");
        return prototype ?? throw new InvalidDataException($"missing callback prototype for '{s}'");
    }

    private static AbiType Prototype(string s, AbiType result, AbiType[] args)
    {
        if (result.Callback != null || args.Any(t => t.Callback != null || t.Size == 0))
            throw new InvalidDataException($"unsupported nested callback or void parameter in '{s}'");
        return new("usize", 8, 8, Signature(args.Select(t => t.Name), result.Name));
    }
}
