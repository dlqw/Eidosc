using System.Reflection;
using System.Text.Json;
using System.Text.Json.Serialization;
using Eidosc.Bindgen.Models;

namespace Eidosc.Bindgen;

public static class Program
{
    private const string Help = """
        Usage: Eidosc.Bindgen <ir.json> [--library <name>] [--output <dir>] [--target <triple>] [--allow-partial]

        --library <name>  Output stem and module name (default: header stem)
        --output <dir>    Output directory (default: current directory)
        --target <triple> C ABI for platform-sized types (default: IR target or host)
        --allow-partial   Report and skip unsupported declarations instead of failing

        The generated <name>_ffi.eidos exposes the C symbols under an uppercase module.
        Compile <name>_shim.c when present to check layout against the original header.
        """;

    public static int Main(string[] args)
    {
        if (args is ["--version"])
        {
            var assembly = typeof(Program).Assembly;
            Console.WriteLine(
                assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion
                ?? assembly.GetName().Version?.ToString()
                ?? "unknown");
            return 0;
        }
        if (args is ["--help"] or ["-h"])
        {
            Console.WriteLine(Help);
            return 0;
        }
        if (args.Length == 0)
        {
            Console.Error.WriteLine(Help);
            return 1;
        }
        try
        {
            return Run(args);
        }
        catch (Exception e) when (e is IOException or InvalidDataException or UnauthorizedAccessException
                                   or JsonException or ArgumentException or OverflowException)
        {
            Console.Error.WriteLine($"Error: {e.Message}");
            return 1;
        }
    }

    private static int Run(string[] args)
    {
        string? library = null, target = null;
        string output = Directory.GetCurrentDirectory();
        bool partial = false;
        for (int i = 1; i < args.Length; i++)
        {
            var flag = args[i];
            if (flag == "--allow-partial") { partial = true; continue; }
            if (flag is not ("--library" or "--output" or "--target"))
                throw new ArgumentException($"unknown option '{flag}'");
            if (++i == args.Length || args[i].StartsWith("--", StringComparison.Ordinal) || string.IsNullOrWhiteSpace(args[i]))
                throw new ArgumentException($"missing value for {flag}");
            switch (flag)
            {
                case "--library": library = args[i]; break;
                case "--output": output = args[i]; break;
                case "--target": target = args[i]; break;
            }
        }

        var options = new JsonSerializerOptions
        {
            PropertyNameCaseInsensitive = true,
            RespectNullableAnnotations = true,
            AllowDuplicateProperties = false,
            UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
            Converters = { new KindConverter() }
        };
        using var input = JsonDocument.Parse(File.ReadAllText(args[0]));
        CheckLists(input.RootElement);
        var ir = input.Deserialize<CHeaderIr>(options) ?? throw new JsonException("expected C header IR");
        library ??= Path.GetFileNameWithoutExtension(ir.Header.Replace('\\', '/'));
        var bindings = new EidosBindingGenerator(ir, library, target).Generate();
        foreach (var diagnostic in bindings.Diagnostics)
            Console.Error.WriteLine($"{(partial ? "Skipped" : "Error")}: {diagnostic}");
        if (!partial && bindings.Diagnostics.Count != 0) return 1;

        Directory.CreateDirectory(output);
        var source = Path.Combine(output, $"{library}_ffi.eidos");
        var checks = Path.Combine(output, $"{library}_shim.c");
        Publish(source, checks, bindings);
        if (bindings.LayoutChecks != null) Console.WriteLine($"Generated: {checks}");
        else if (File.Exists(checks))
            Console.Error.WriteLine($"No layout checks generated. Exclude the previous file {checks} from this build.");
        Console.WriteLine($"Generated: {source}");
        Console.WriteLine($"Functions: {ir.Functions.Count}");
        Console.WriteLine($"Structs:   {ir.Structs.Count}");
        Console.WriteLine($"Enums:     {ir.Enums.Count}");
        Console.WriteLine($"Typedefs:  {ir.Typedefs.Count}");
        return 0;
    }

    // System.Text.Json enforces non-null properties but not collection elements.
    private static void CheckLists(JsonElement node)
    {
        if (node.ValueKind == JsonValueKind.Object)
            foreach (var item in node.EnumerateObject()) CheckLists(item.Value);
        if (node.ValueKind != JsonValueKind.Array) return;
        foreach (var item in node.EnumerateArray())
        {
            if (item.ValueKind == JsonValueKind.Null) throw new JsonException("null list entry in IR");
            CheckLists(item);
        }
    }

    private static void Publish(string source, string checks, Bindings bindings)
    {
        var suffix = "." + Guid.NewGuid().ToString("N") + ".tmp";
        var stagedSource = source + suffix;
        var stagedChecks = checks + suffix;
        var previous = checks + suffix + ".bak";
        try
        {
            File.WriteAllText(stagedSource, bindings.Source);
            if (bindings.LayoutChecks == null)
            {
                File.Move(stagedSource, source, overwrite: true);
                return;
            }
            File.WriteAllText(stagedChecks, bindings.LayoutChecks);
            var replacing = File.Exists(checks);
            if (replacing) File.Replace(stagedChecks, checks, previous);
            else File.Move(stagedChecks, checks);
            try
            {
                File.Move(stagedSource, source, overwrite: true);
            }
            catch
            {
                // Keep the previous file available if recovery itself fails.
                if (replacing) File.Move(previous, checks, overwrite: true);
                else File.Delete(checks);
                throw;
            }
            if (replacing) File.Delete(previous);
        }
        finally
        {
            File.Delete(stagedChecks);
            File.Delete(stagedSource);
        }
    }

    private sealed class KindConverter : JsonConverter<CTypeKind>
    {
        public override CTypeKind Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType == JsonTokenType.Number && reader.TryGetInt32(out var n) && Enum.IsDefined((CTypeKind)n))
                return (CTypeKind)n;
            if (reader.TokenType == JsonTokenType.String)
            {
                var key = reader.GetString()!.Replace("_", "");
                foreach (var kind in Enum.GetValues<CTypeKind>())
                    if (kind.ToString().Equals(key, StringComparison.OrdinalIgnoreCase)) return kind;
            }
            throw new JsonException("unrecognized C type kind");
        }

        public override void Write(Utf8JsonWriter writer, CTypeKind value, JsonSerializerOptions options) =>
            writer.WriteStringValue(value.ToString());
    }
}
