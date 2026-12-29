using System.Text;
using Eidosc.Bindgen.Models;

namespace Eidosc.Bindgen;

// The native backend passes @repr(C) records directly. Keep the companion
// translation unit for compile-time checks against the actual C header.
internal sealed class CShimGenerator
{
    private readonly StringBuilder assertions = new();

    public void Record(RecordLayout layout)
    {
        var st = layout.Source;
        var type = string.IsNullOrEmpty(st.TypedefName) ? $"struct {st.Name}" : st.TypedefName;
        Assert($"sizeof({type})", layout.Type.Size);
        Assert($"_Alignof({type})", layout.Type.Alignment);
        foreach (var field in layout.Fields)
        {
            var name = field.Source.Name;
            Assert($"EIDOS_OFFSETOF({type}, {name})", field.Offset);
            Assert($"sizeof((({type} *)0)->{name})", field.Type.Size);
        }
    }

    public void Enum(CEnumInfo en, AbiType t)
    {
        if (string.IsNullOrEmpty(en.TypedefName) && string.IsNullOrEmpty(en.Name)) return;
        var type = string.IsNullOrEmpty(en.TypedefName) ? $"enum {en.Name}" : en.TypedefName;
        Assert($"sizeof({type})", t.Size);
        if (en.UnderlyingIsSigned != null)
            Assert($"(({type})-1 < ({type})0)", en.UnderlyingIsSigned.Value ? 1 : 0);
    }

    private void Assert(string expression, int expected) =>
        assertions.AppendLine($"_Static_assert({expression} == {expected}, \"{expression}\");");

    public string? Generate(string header)
    {
        if (assertions.Length == 0) return null;
        var file = Path.GetFileName(header.Replace('\\', '/'));
        if (file.Length == 0 || file.Contains('"') || file.Any(char.IsControl))
            throw new InvalidDataException("a valid header filename is required for C layout checks");
        return $"""
            // Eidos binding layout checks. Compile with the same target and flags as the library.
            #include "{file}"
            #ifdef __clang__
            #define EIDOS_OFFSETOF __builtin_offsetof
            #else
            #include <stddef.h>
            #define EIDOS_OFFSETOF offsetof
            #endif

            {assertions}
            """;
    }
}
