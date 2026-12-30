using System.Text.Json.Serialization;

namespace Eidosc.Bindgen.Models;

public enum CTypeKind
{
    Void,
    Primitive,
    Pointer,
    ConstQualified,
    Struct,
    Enum,
    Typedef,
    Array,
    FunctionPtr,
    Unknown
}

public sealed record CTypeInfo
{
    [JsonPropertyName("kind")]
    public CTypeKind Kind { get; init; } = CTypeKind.Unknown;
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";
    [JsonPropertyName("spelling")]
    public string Spelling { get; init; } = "";
    [JsonPropertyName("is_const")]
    public bool IsConst { get; init; }
    [JsonPropertyName("is_unsigned")]
    public bool? IsUnsigned { get; init; }
    [JsonPropertyName("pointer_depth")]
    public int PointerDepth { get; init; }
    [JsonPropertyName("array_size")]
    public int ArraySize { get; init; }

    [JsonPropertyName("size")]
    public int? Size { get; init; }
    [JsonPropertyName("alignment")]
    public int? Alignment { get; init; }
    [JsonPropertyName("return_type")]
    public CTypeInfo? ReturnType { get; init; }
    [JsonPropertyName("params")]
    public List<CParamInfo>? Params { get; init; }
    [JsonPropertyName("is_variadic")]
    public bool IsVariadic { get; init; }
    [JsonPropertyName("calling_convention")]
    public string? CallingConvention { get; init; }

    // Earlier .NET serializers included these derived properties in the IR.
    // Only the actual type metadata determines the ABI.
    [JsonIgnore] public bool IsPointer { get; }
    [JsonIgnore] public bool IsCharPointer { get; }
    [JsonIgnore] public bool IsVoidPointer { get; }
    [JsonIgnore] public bool IsStructValue { get; }
    [JsonIgnore] public bool IsEnumValue { get; }
}

public sealed record CParamInfo
{
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";
    [JsonPropertyName("type")]
    public CTypeInfo Type { get; init; } = new();
}

public sealed record CFunctionInfo
{
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";
    [JsonPropertyName("return_type")]
    public CTypeInfo ReturnType { get; init; } = new();
    [JsonPropertyName("is_variadic")]
    public bool IsVariadic { get; init; }
    [JsonPropertyName("params")]
    public List<CParamInfo> Params { get; init; } = [];
    [JsonPropertyName("is_static")]
    public bool IsStatic { get; init; }
    [JsonPropertyName("is_inline")]
    public bool IsInline { get; init; }
    [JsonPropertyName("calling_convention")]
    public string? CallingConvention { get; init; }
}

public sealed record CFieldInfo
{
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";
    [JsonPropertyName("type")]
    public CTypeInfo Type { get; init; } = new();
    [JsonPropertyName("offset")]
    public int? Offset { get; init; }
    [JsonPropertyName("is_bitfield")]
    public bool IsBitfield { get; init; }
    [JsonPropertyName("bit_width")]
    public int? BitWidth { get; init; }
    [JsonPropertyName("size")]
    public int? Size { get; init; }
}

public sealed record CStructInfo
{
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";
    [JsonPropertyName("typedef_name")]
    public string? TypedefName { get; init; }
    [JsonPropertyName("fields")]
    public List<CFieldInfo> Fields { get; init; } = [];
    [JsonPropertyName("is_union")]
    public bool IsUnion { get; init; }
    [JsonPropertyName("is_packed")]
    public bool IsPacked { get; init; }
    [JsonPropertyName("size")]
    public int? Size { get; init; }
    [JsonPropertyName("alignment")]
    public int? Alignment { get; init; }

    public string EffectiveName => string.IsNullOrEmpty(TypedefName) ? Name : TypedefName;
}

public sealed record CEnumValueInfo
{
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";
    [JsonPropertyName("value")]
    public required Int128 Value { get; init; }
}

public sealed record CEnumInfo
{
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";
    [JsonPropertyName("typedef_name")]
    public string? TypedefName { get; init; }
    [JsonPropertyName("values")]
    public List<CEnumValueInfo> Values { get; init; } = [];
    [JsonPropertyName("underlying_is_signed")]
    public bool? UnderlyingIsSigned { get; init; }
    [JsonPropertyName("size")]
    public int? Size { get; init; }

    public string EffectiveName => string.IsNullOrEmpty(TypedefName) ? Name : TypedefName;
}

public sealed record CTypedefInfo
{
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";
    [JsonPropertyName("underlying")]
    public string Underlying { get; init; } = "";
}

public sealed record CHeaderIr
{
    [JsonPropertyName("header")]
    public string Header { get; init; } = "";
    [JsonPropertyName("target")]
    public string? Target { get; init; }
    [JsonPropertyName("functions")]
    public List<CFunctionInfo> Functions { get; init; } = [];
    [JsonPropertyName("structs")]
    public List<CStructInfo> Structs { get; init; } = [];
    [JsonPropertyName("enums")]
    public List<CEnumInfo> Enums { get; init; } = [];
    [JsonPropertyName("typedefs")]
    public List<CTypedefInfo> Typedefs { get; init; } = [];
}
