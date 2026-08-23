using Eidosc.ProjectSystem;

namespace Eidosc.Bindgen;

/// <summary>
/// Derives the generated Eidos module identity from the native C library name.
/// The module is flat and named after the library (for example raylib -> Raylib),
/// replacing the previous internal "Raw" name.
/// </summary>
public static class BindingModuleNaming
{
    public const string DefaultLibrary = "native";

    public static string GetModuleName(string? library)
    {
        return ManifestNamingRules.NormalizeModulePathSegment(
            string.IsNullOrWhiteSpace(library) ? DefaultLibrary : library);
    }

    public static string GetModuleFileName(string? library)
    {
        return $"{ManifestNamingRules.NormalizeDependencyAlias(
            string.IsNullOrWhiteSpace(library) ? DefaultLibrary : library)}.eidos";
    }

    public static string GetEntryPath(string? library) => $"src/{GetModuleFileName(library)}";
}
