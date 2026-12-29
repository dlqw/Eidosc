namespace Eidosup.Installation;

using Eidosup.Diagnostics;
using Eidosup.Distribution;

public sealed class ReleaseAssetLocator
{
    public const string EidoscTagPrefix = "eidosc-v";
    public const string ChecksumAssetName = "SHA256SUMS";

    public string GetEidoscBundleAssetName(string version, PlatformContext platform)
    {
        var normalizedVersion = NormalizeVersion(version);
        return $"eidosc-v{normalizedVersion}-{platform.Rid}.zip";
    }

    public string GetToolchainManifestAssetName(string version, PlatformContext platform)
    {
        var normalizedVersion = NormalizeVersion(version);
        return $"eidos-toolchain-v{normalizedVersion}-{platform.Rid}.json";
    }

    public EidosReleaseAsset ResolveEidoscBundleAsset(EidosReleaseInfo release, PlatformContext platform)
    {
        var expected = GetEidoscBundleAssetName(release.NormalizedVersion, platform);
        return release.Assets.FirstOrDefault(asset => string.Equals(asset.Name, expected, StringComparison.Ordinal))
            ?? throw new EidosupException(
                EidosupErrorCode.MissingReleaseAsset,
                EidosupExitCodes.MissingAsset,
                $"Release '{release.TagName}' does not contain asset '{expected}'.",
                "Select a release that publishes an Eidosc bundle for the detected host RID.");
    }

    public EidosReleaseAsset ResolveToolchainManifestAsset(EidosReleaseInfo release, PlatformContext platform)
    {
        var version = release.NormalizedVersion;
        var expected = GetToolchainManifestAssetName(version, platform);
        var manifest = release.Assets.FirstOrDefault(asset => string.Equals(asset.Name, expected, StringComparison.Ordinal));
        if (manifest is not null)
        {
            return manifest;
        }

        var sdk = platform.Rid switch
        {
            "win-x64" => $"eidosc-{version}-windows-x64.zip",
            "linux-x64" or "linux-arm64" => $"eidosc-{version}-{platform.Rid}.tar.gz",
            _ => null
        };
        var bundle = GetEidoscBundleAssetName(version, platform);
        if (sdk is not null && release.Assets.Any(asset => asset.Name == sdk) &&
            !release.Assets.Any(asset => asset.Name == bundle))
        {
            var verify = release.Assets.Any(asset => asset.Name == "SHA256SUMS.txt")
                ? "Verify the SDK against SHA256SUMS.txt"
                : "Verify the SDK's SHA-256";
            var command = platform.IsWindows
                ? @"run '.\Enable-Eidos.ps1' in PowerShell"
                : "run 'EIDOS_SYSROOT=\"$PWD\" EIDOS_RUNTIME_ROOT=\"$PWD\" ./bin/eidosc doctor'";
            throw new EidosupException(
                EidosupErrorCode.MissingReleaseAsset,
                EidosupExitCodes.MissingAsset,
                $"Eidosup requires '{expected}'. Release '{release.TagName}' only provides the standalone SDK '{sdk}' for this host.",
                $"{verify} before extracting it. From the SDK root, {command}.");
        }

        throw new EidosupException(
            EidosupErrorCode.MissingReleaseAsset,
            EidosupExitCodes.MissingAsset,
            $"Release '{release.TagName}' does not contain asset '{expected}'.",
            "Select a release that publishes a signed component manifest for the detected host RID.");
    }

    public EidosReleaseAsset ResolveChecksumAsset(EidosReleaseInfo release) =>
        release.Assets.FirstOrDefault(asset => string.Equals(asset.Name, ChecksumAssetName, StringComparison.Ordinal))
        ?? throw new EidosupException(
            EidosupErrorCode.MissingReleaseAsset,
            EidosupExitCodes.MissingAsset,
            $"Release '{release.TagName}' does not contain '{ChecksumAssetName}'.",
            "Use a release that publishes a checksum manifest for every installable asset.");

    public static string NormalizeVersion(string version)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(version);
        var normalized = version;
        if (normalized.StartsWith(EidoscTagPrefix, StringComparison.Ordinal))
        {
            normalized = normalized[EidoscTagPrefix.Length..];
        }
        else if (normalized.StartsWith('v'))
        {
            normalized = normalized[1..];
        }

        var semanticVersion = SemanticVersion.Parse(normalized);
        return semanticVersion.ToString();
    }
}
